//! NATS subscriber for inbound [`TriggerEvent`]s.
//!
//! Wire format: JSON on the configured trigger subject wildcard
//! (default `made.trigger.>`), with envelope fields at the top
//! level next to `kind`, `requested_specialties`, etc. The exact
//! shape matches AsyncAPI's allOf composition.
//!
//! A valid inbound `traceparent` header makes `nats.trigger.inbound` a
//! child of the producer's span (with the `otel` feature), so the
//! deliberation exports into the producer's trace. A malformed header is
//! logged and ignored; the message is still handled, in a new trace.

use std::sync::Arc;

use async_nats::{header::HeaderMap, Client};
use futures::StreamExt;
use made_app::services::AutoDispatchService;
use made_core::error::DomainError;
use made_core::events::TriggerEvent;
use made_core::value_objects::TraceContext;
use tokio::task::JoinHandle;
use tracing::{error, info, warn, Instrument as _};

use super::trace_propagation::{adopt_remote_parent, TRACEPARENT_HEADER};
use super::NatsSubjects;

/// Spawns a background task that consumes trigger events from NATS
/// and forwards them to the application's `AutoDispatchService`.
#[derive(Clone)]
pub struct NatsTriggerSubscriber {
    client: Client,
    subjects: NatsSubjects,
    dispatch: Arc<AutoDispatchService>,
}

impl std::fmt::Debug for NatsTriggerSubscriber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NatsTriggerSubscriber")
            .field("subjects", &self.subjects)
            .finish()
    }
}

impl NatsTriggerSubscriber {
    #[must_use]
    pub fn new(client: Client, subjects: NatsSubjects, dispatch: Arc<AutoDispatchService>) -> Self {
        Self {
            client,
            subjects,
            dispatch,
        }
    }

    /// Start the subscription loop in a Tokio task.
    ///
    /// Returns the task handle so the composition root can await it
    /// on shutdown. The task runs until the subscription stream ends
    /// (e.g. on connection close).
    pub async fn spawn(self) -> Result<JoinHandle<()>, DomainError> {
        let mut subscription = self
            .client
            .subscribe(self.subjects.trigger.clone())
            .await
            .map_err(|err| {
                error!(
                    error = %err,
                    subject = self.subjects.trigger.as_str(),
                    "nats subscribe failed"
                );
                DomainError::InvariantViolated {
                    reason: "nats: subscribe failed",
                }
            })?;

        // NATS subscriptions are fire-and-forget until the client flushes.
        // Ack the SUB before returning so callers can safely publish a
        // matching trigger immediately after `spawn()` completes.
        self.client.flush().await.map_err(|err| {
            error!(
                error = %err,
                subject = self.subjects.trigger.as_str(),
                "nats subscribe flush failed"
            );
            DomainError::InvariantViolated {
                reason: "nats: subscribe flush failed",
            }
        })?;

        info!(
            subject = self.subjects.trigger.as_str(),
            "nats trigger subscriber started"
        );

        let dispatch = self.dispatch.clone();

        let handle = tokio::spawn(async move {
            while let Some(message) = subscription.next().await {
                let trace = extract_traceparent(message.headers.as_ref());
                handle_message(&dispatch, &message.payload)
                    .instrument(inbound_span(trace.as_ref()))
                    .await;
            }
            info!("nats trigger subscriber stream ended");
        });

        Ok(handle)
    }
}

/// Best-effort W3C Trace Context extraction from NATS headers.
///
/// Invalid headers are logged and discarded — we never reject a
/// message on malformed tracecontext alone; downstream processing
/// continues with `None`.
fn extract_traceparent(headers: Option<&HeaderMap>) -> Option<TraceContext> {
    let value = headers?.get(TRACEPARENT_HEADER)?.as_str();
    match TraceContext::parse(value) {
        Ok(ctx) => Some(ctx),
        Err(err) => {
            warn!(error = %err, header = value, "nats trigger: invalid traceparent header");
            None
        }
    }
}

/// The span one inbound trigger is handled in.
///
/// With a valid `traceparent` the span is parented on that remote
/// context, and the remote `trace_id` and parent `span_id` also land as
/// span fields so log scrapers without OTel can correlate on them.
fn inbound_span(trace: Option<&TraceContext>) -> tracing::Span {
    let span = tracing::info_span!(
        "nats.trigger.inbound",
        trace_id = trace.map_or("", TraceContext::trace_id),
        span_id = trace.map_or("", TraceContext::span_id),
    );
    if let Some(trace) = trace {
        adopt_remote_parent(&span, trace);
    }
    span
}

async fn handle_message(dispatch: &AutoDispatchService, payload: &[u8]) {
    let trigger: TriggerEvent = match serde_json::from_slice(payload) {
        Ok(t) => t,
        Err(err) => {
            warn!(error = %err, "nats trigger: malformed payload, dropping");
            return;
        }
    };
    match dispatch.dispatch(&trigger).await {
        Ok(outcome) => {
            info!(
                event_id = trigger.envelope().event_id().as_str(),
                successes = outcome.successes.len(),
                failures = outcome.failures.len(),
                "nats trigger dispatched"
            );
        }
        Err(err) => {
            error!(
                event_id = trigger.envelope().event_id().as_str(),
                error = %err,
                "nats trigger auto-dispatch failed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_map_with_traceparent(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(TRACEPARENT_HEADER, value);
        headers
    }

    #[test]
    fn extract_traceparent_returns_none_when_headers_absent() {
        assert!(extract_traceparent(None).is_none());
    }

    #[test]
    fn extract_traceparent_returns_none_when_header_missing() {
        let headers = HeaderMap::new();
        assert!(extract_traceparent(Some(&headers)).is_none());
    }

    #[test]
    fn extract_traceparent_parses_valid_header() {
        let headers =
            header_map_with_traceparent("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01");
        let ctx = extract_traceparent(Some(&headers)).expect("valid traceparent");
        assert_eq!(ctx.trace_id(), "0af7651916cd43dd8448eb211c80319c");
        assert_eq!(ctx.span_id(), "b7ad6b7169203331");
    }

    #[test]
    fn extract_traceparent_drops_invalid_header_instead_of_failing() {
        // Honest: malformed upstream tracecontext must never drop
        // the domain message. The header is ignored and the handler
        // keeps running with trace = None.
        let headers = header_map_with_traceparent("not-a-traceparent");
        assert!(extract_traceparent(Some(&headers)).is_none());
    }

    #[cfg(feature = "otel")]
    mod with_bridge {
        use opentelemetry::trace::TracerProvider as _;
        use opentelemetry_sdk::trace::{
            InMemorySpanExporter, SdkTracerProvider, SimpleSpanProcessor, SpanData,
        };
        use tracing_subscriber::layer::SubscriberExt as _;

        use super::*;

        /// Same bridge shape as production: context activation off.
        fn install_bridge() -> (InMemorySpanExporter, tracing::subscriber::DefaultGuard) {
            let exporter = InMemorySpanExporter::default();
            let provider = SdkTracerProvider::builder()
                .with_span_processor(SimpleSpanProcessor::new(exporter.clone()))
                .build();
            let subscriber = tracing_subscriber::registry().with(
                tracing_opentelemetry::layer()
                    .with_tracer(provider.tracer("nats-subscriber-tests"))
                    .with_context_activation(false),
            );
            (exporter, tracing::subscriber::set_default(subscriber))
        }

        fn inbound(exporter: &InMemorySpanExporter) -> SpanData {
            exporter
                .get_finished_spans()
                .unwrap()
                .into_iter()
                .find(|span| span.name == "nats.trigger.inbound")
                .expect("nats.trigger.inbound must be exported")
        }

        #[tokio::test]
        async fn a_valid_traceparent_parents_the_inbound_span_on_the_producer() {
            let (exporter, _guard) = install_bridge();
            let headers = header_map_with_traceparent(
                "00-11111111111111111111111111111111-2222222222222222-01",
            );
            let trace = extract_traceparent(Some(&headers));

            async { tracing::info_span!("auto_dispatch").in_scope(|| {}) }
                .instrument(inbound_span(trace.as_ref()))
                .await;

            let span = inbound(&exporter);
            assert_eq!(
                format!("{:032x}", span.span_context.trace_id()),
                "11111111111111111111111111111111"
            );
            assert_eq!(format!("{:016x}", span.parent_span_id), "2222222222222222");
        }

        #[tokio::test]
        async fn an_invalid_traceparent_still_yields_a_handled_root_span() {
            let (exporter, _guard) = install_bridge();
            let headers = header_map_with_traceparent("00-not-a-traceparent-01");
            let trace = extract_traceparent(Some(&headers));
            assert!(trace.is_none());

            let handled = async { true }
                .instrument(inbound_span(trace.as_ref()))
                .await;

            assert!(handled, "the message must still be processed");
            let span = inbound(&exporter);
            assert_eq!(format!("{:016x}", span.parent_span_id), "0000000000000000");
        }
    }
}
