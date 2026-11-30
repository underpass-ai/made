//! W3C Trace Context across the NATS boundary.
//!
//! Three decisions live here so every NATS adapter takes them the same way:
//!
//! - an inbound `traceparent` becomes the OpenTelemetry parent of the span
//!   that handles the message ([`adopt_remote_parent`]);
//! - an outbound message carries the context of the span that publishes it,
//!   and a freshly generated one only when there is no such span
//!   ([`outbound_trace_context`]);
//! - a ceremony record keeps the trace it was sealed under, even when the
//!   publisher that drains the global cursor runs under another trace
//!   ([`ceremony_record_trace_context`]).
//!
//! The span context is read with `tracing::Span::current().context()`, not
//! `opentelemetry::Context::current()`. MADE installs the bridge with context
//! activation turned off, so the OpenTelemetry "current" context stays empty
//! while a `tracing` span is entered; asking the span itself builds its
//! OpenTelemetry context on demand.
//!
//! Without the `otel` feature there is no bridge: no parent is adopted and
//! the current span never has a context, so outbound headers are generated
//! as they always were.

use async_nats::header::HeaderMap;
use made_core::value_objects::TraceContext;

/// NATS header name for W3C Trace Context propagation.
pub(super) const TRACEPARENT_HEADER: &str = "traceparent";

/// The trace context an outbound message should carry: the current span's
/// when it has a valid one, else a new root.
pub(super) fn outbound_trace_context() -> TraceContext {
    current_span_trace_context().unwrap_or_else(TraceContext::generate)
}

/// The trace context a published ceremony record should carry.
///
/// The ceremony publisher drains one global cursor, so the span it happens to
/// run under may belong to whichever operation woke it, not to the record.
/// The record's sealed trace id wins: the current span is used only when it
/// is in that same trace. A record from another trace keeps its trace id with
/// a new span id, because the record stores no span id of its own.
pub(super) fn ceremony_record_trace_context(record_trace_id: Option<&str>) -> TraceContext {
    let current = current_span_trace_context();
    let Some(record_trace_id) = record_trace_id else {
        return current.unwrap_or_else(TraceContext::generate);
    };
    match current {
        Some(current) if current.trace_id() == record_trace_id => current,
        _ => {
            let fresh = TraceContext::generate();
            TraceContext::new(record_trace_id, fresh.span_id(), fresh.flags()).unwrap_or(fresh)
        }
    }
}

/// Headers carrying `trace` as a W3C `traceparent`.
pub(super) fn traceparent_headers(trace: &TraceContext) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(TRACEPARENT_HEADER, trace.to_header().as_str());
    headers
}

#[cfg(feature = "otel")]
pub(super) use enabled::{adopt_remote_parent, current_span_trace_context};

/// Without the OpenTelemetry bridge there is no parent to adopt.
#[cfg(not(feature = "otel"))]
pub(super) fn adopt_remote_parent(_span: &tracing::Span, _remote: &TraceContext) {}

/// Without the OpenTelemetry bridge no span has a trace context.
#[cfg(not(feature = "otel"))]
pub(super) fn current_span_trace_context() -> Option<TraceContext> {
    None
}

#[cfg(feature = "otel")]
mod enabled {
    use made_core::value_objects::TraceContext;
    use opentelemetry::trace::{
        SpanContext, SpanId, TraceContextExt as _, TraceFlags, TraceId, TraceState,
    };
    use tracing_opentelemetry::{OpenTelemetrySpanExt as _, SetParentError};

    /// Make `span` a child of the remote context `remote`.
    ///
    /// Must run before anything starts the span's OpenTelemetry context
    /// (entering it is fine while context activation is off; creating a
    /// child span or reading `span.context()` is not). A refusal is logged,
    /// never fatal: the message is still handled, in a trace of its own.
    pub(in crate::nats) fn adopt_remote_parent(span: &tracing::Span, remote: &TraceContext) {
        let Some(remote) = remote_span_context(remote) else {
            tracing::warn!(
                trace_id = remote.trace_id(),
                "nats trace: traceparent could not be mapped to an OpenTelemetry context"
            );
            return;
        };
        let parent = opentelemetry::Context::new().with_remote_span_context(remote);
        match span.set_parent(parent) {
            Ok(()) => {}
            Err(SetParentError::SpanDisabled) => {
                tracing::debug!("nats trace: span filtered out, no parent to set");
            }
            Err(other) => tracing::warn!(
                error = ?other,
                "nats trace: inbound traceparent was not adopted; this span will export as \
                 its own trace"
            ),
        }
    }

    /// The current `tracing` span's OpenTelemetry context, when it is valid.
    pub(in crate::nats) fn current_span_trace_context() -> Option<TraceContext> {
        let context = tracing::Span::current().context();
        let span = context.span();
        let span_context = span.span_context();
        if !span_context.is_valid() {
            return None;
        }
        TraceContext::new(
            span_context.trace_id().to_string(),
            span_context.span_id().to_string(),
            format!("{:02x}", span_context.trace_flags().to_u8()),
        )
        .ok()
    }

    fn remote_span_context(remote: &TraceContext) -> Option<SpanContext> {
        let trace_id = TraceId::from_hex(remote.trace_id()).ok()?;
        let span_id = SpanId::from_hex(remote.span_id()).ok()?;
        let flags = u8::from_str_radix(remote.flags(), 16).ok()?;
        let context = SpanContext::new(
            trace_id,
            span_id,
            TraceFlags::new(flags),
            true,
            TraceState::default(),
        );
        context.is_valid().then_some(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_carry_the_traceparent_of_the_given_context() {
        let trace =
            TraceContext::parse("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01").unwrap();
        let headers = traceparent_headers(&trace);
        assert_eq!(
            headers.get(TRACEPARENT_HEADER).unwrap().as_str(),
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01"
        );
    }

    #[test]
    fn with_no_span_an_outbound_message_gets_a_fresh_valid_context() {
        let first = outbound_trace_context();
        let second = outbound_trace_context();
        assert!(TraceContext::parse(&first.to_header()).is_ok());
        assert_ne!(first.trace_id(), second.trace_id());
    }

    #[test]
    fn with_no_span_a_ceremony_record_keeps_its_sealed_trace_id() {
        let trace = ceremony_record_trace_context(Some("0af7651916cd43dd8448eb211c80319c"));
        assert_eq!(trace.trace_id(), "0af7651916cd43dd8448eb211c80319c");
        assert!(TraceContext::parse(&trace.to_header()).is_ok());
    }

    #[test]
    fn a_ceremony_record_without_trace_and_no_span_gets_a_fresh_context() {
        let trace = ceremony_record_trace_context(None);
        assert!(TraceContext::parse(&trace.to_header()).is_ok());
    }

    #[cfg(feature = "otel")]
    mod with_bridge {
        use std::collections::HashMap;

        use opentelemetry::propagation::TextMapPropagator as _;
        use opentelemetry::trace::{TraceContextExt as _, TracerProvider as _};
        use opentelemetry_sdk::propagation::TraceContextPropagator;
        use opentelemetry_sdk::trace::{
            InMemorySpanExporter, SdkTracerProvider, SimpleSpanProcessor, SpanData,
        };
        use tracing_opentelemetry::OpenTelemetrySpanExt as _;
        use tracing_subscriber::layer::SubscriberExt as _;

        use super::*;

        const REMOTE: &str = "00-11111111111111111111111111111111-2222222222222222-01";

        /// Mirrors the production bridge, including `with_context_activation(false)`:
        /// with activation on, these tests would pass while production failed.
        fn install_bridge() -> (InMemorySpanExporter, tracing::subscriber::DefaultGuard) {
            let exporter = InMemorySpanExporter::default();
            let provider = SdkTracerProvider::builder()
                .with_span_processor(SimpleSpanProcessor::new(exporter.clone()))
                .build();
            let subscriber = tracing_subscriber::registry().with(
                tracing_opentelemetry::layer()
                    .with_tracer(provider.tracer("nats-trace-tests"))
                    .with_context_activation(false),
            );
            (exporter, tracing::subscriber::set_default(subscriber))
        }

        fn exported(exporter: &InMemorySpanExporter, name: &str) -> SpanData {
            exporter
                .get_finished_spans()
                .unwrap()
                .into_iter()
                .find(|span| span.name == name)
                .unwrap_or_else(|| panic!("no exported span named `{name}`"))
        }

        #[test]
        fn an_adopted_traceparent_parents_the_exported_span() {
            let (exporter, _guard) = install_bridge();
            let remote = TraceContext::parse(REMOTE).unwrap();
            {
                let span = tracing::info_span!("nats.test.inbound");
                adopt_remote_parent(&span, &remote);
                let _entered = span.enter();
                tracing::info_span!("nats.test.child").in_scope(|| {});
            }

            let inbound = exported(&exporter, "nats.test.inbound");
            assert_eq!(
                format!("{:032x}", inbound.span_context.trace_id()),
                "11111111111111111111111111111111"
            );
            assert_eq!(
                format!("{:016x}", inbound.parent_span_id),
                "2222222222222222"
            );
            let child = exported(&exporter, "nats.test.child");
            assert_eq!(
                child.span_context.trace_id(),
                inbound.span_context.trace_id()
            );
            assert_eq!(child.parent_span_id, inbound.span_context.span_id());
        }

        #[test]
        fn the_adopted_parent_matches_what_a_w3c_propagator_extracts() {
            let (_exporter, _guard) = install_bridge();
            let remote = TraceContext::parse(REMOTE).unwrap();
            let carrier = HashMap::from([("traceparent".to_owned(), REMOTE.to_owned())]);
            let extracted = TraceContextPropagator::new().extract(&carrier);

            let span = tracing::info_span!("nats.test.propagator");
            adopt_remote_parent(&span, &remote);
            let ours = span.context();

            // The span's own trace is the remote one, exactly as a W3C
            // propagator reads the header.
            assert_eq!(
                ours.span().span_context().trace_id(),
                extracted.span().span_context().trace_id()
            );
        }

        #[test]
        fn an_outbound_message_carries_the_publishing_span_context() {
            let (exporter, _guard) = install_bridge();
            let remote = TraceContext::parse(REMOTE).unwrap();
            let (outbound, injected) = {
                let span = tracing::info_span!("nats.test.publisher");
                adopt_remote_parent(&span, &remote);
                let _entered = span.enter();
                let mut injected = HashMap::new();
                TraceContextPropagator::new()
                    .inject_context(&tracing::Span::current().context(), &mut injected);
                (outbound_trace_context(), injected)
            };

            let publisher = exported(&exporter, "nats.test.publisher");
            assert_eq!(outbound.trace_id(), "11111111111111111111111111111111");
            assert_eq!(
                outbound.span_id(),
                format!("{:016x}", publisher.span_context.span_id()),
                "the header must name the span that published, not its remote parent"
            );
            assert_eq!(
                injected.get("traceparent").map(String::as_str),
                Some(outbound.to_header().as_str()),
                "the header must be what a W3C propagator would inject"
            );
        }

        #[test]
        fn a_ceremony_record_in_the_current_trace_takes_the_current_span() {
            let (_exporter, _guard) = install_bridge();
            let remote = TraceContext::parse(REMOTE).unwrap();
            let span = tracing::info_span!("nats.test.ceremony");
            adopt_remote_parent(&span, &remote);
            let _entered = span.enter();

            let current = current_span_trace_context().unwrap();
            let trace = ceremony_record_trace_context(Some("11111111111111111111111111111111"));
            assert_eq!(trace, current);
        }

        #[test]
        fn a_ceremony_record_from_another_trace_keeps_its_own_trace_id() {
            let (_exporter, _guard) = install_bridge();
            let remote = TraceContext::parse(REMOTE).unwrap();
            let span = tracing::info_span!("nats.test.drain");
            adopt_remote_parent(&span, &remote);
            let _entered = span.enter();

            let trace = ceremony_record_trace_context(Some("0af7651916cd43dd8448eb211c80319c"));
            assert_eq!(trace.trace_id(), "0af7651916cd43dd8448eb211c80319c");
            assert_ne!(trace.span_id(), "2222222222222222");
        }

        #[test]
        fn a_ceremony_record_without_trace_takes_the_current_span() {
            let (_exporter, _guard) = install_bridge();
            let span = tracing::info_span!("nats.test.untraced");
            let _entered = span.enter();

            let current = current_span_trace_context().unwrap();
            assert_eq!(ceremony_record_trace_context(None), current);
        }
    }
}
