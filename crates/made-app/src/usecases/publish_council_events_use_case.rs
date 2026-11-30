use made_core::entities::CouncilJournalEvent;
use made_core::error::DomainError;
use made_core::ports::{ClockPort, CouncilJournalPort, MessagingPort};
use made_core::value_objects::TraceContext;
use made_core::value_objects::{
    CouncilJournalConsumer, CouncilJournalPageLimit, CouncilJournalPosition, DurationMs,
};
use std::sync::Arc;
use tracing::Instrument as _;
use tracing_opentelemetry::{OpenTelemetrySpanExt as _, SetParentError};

/// At-least-once forwarding of the five messaging facts. Configuration and
/// snapshot facts advance this cursor without being invented as bus events.
pub struct PublishCouncilEventsUseCase {
    journal: Arc<dyn CouncilJournalPort>,
    transport: Arc<dyn MessagingPort>,
    clock: Arc<dyn ClockPort>,
}
impl std::fmt::Debug for PublishCouncilEventsUseCase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublishCouncilEventsUseCase")
            .finish_non_exhaustive()
    }
}
impl PublishCouncilEventsUseCase {
    #[must_use]
    pub fn new(
        journal: Arc<dyn CouncilJournalPort>,
        transport: Arc<dyn MessagingPort>,
        clock: Arc<dyn ClockPort>,
    ) -> Self {
        Self {
            journal,
            transport,
            clock,
        }
    }
    pub async fn execute(
        &self,
        consumer: &CouncilJournalConsumer,
        limit: CouncilJournalPageLimit,
    ) -> Result<Vec<CouncilJournalPosition>, DomainError> {
        let mut acknowledged = Vec::new();
        for _ in 0..limit.value() {
            let Some(lease) = self
                .journal
                .lease(consumer, self.clock.now(), DurationMs::from_millis(30_000))
                .await?
            else {
                break;
            };
            let records = self
                .journal
                .read(
                    lease.acknowledged_through(),
                    CouncilJournalPageLimit::new(1)?,
                )
                .await;
            let record = match records {
                Ok(records) => records.into_iter().next(),
                Err(error) => {
                    let _ = self.journal.release(&lease, self.clock.now()).await;
                    return Err(error);
                }
            };
            let Some(record) = record else {
                self.journal.release(&lease, self.clock.now()).await?;
                break;
            };
            let delivery = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                self.deliver(record.event())
                    .instrument(forward_span(record.trace())),
            )
            .await
            .map_err(|_| DomainError::InvariantViolated {
                reason: "council journal forwarding timed out; delivery remains unconfirmed",
            })
            .and_then(std::convert::identity);
            if let Err(error) = delivery {
                let _ = self.journal.release(&lease, self.clock.now()).await;
                return Err(error);
            }
            self.journal
                .acknowledge(&lease, record.position(), self.clock.now())
                .await?;
            acknowledged.push(record.position());
        }
        Ok(acknowledged)
    }
    async fn deliver(&self, event: &CouncilJournalEvent) -> Result<(), DomainError> {
        match event {
            CouncilJournalEvent::TaskDispatched(event) => {
                self.transport.publish_task_dispatched(event).await
            }
            CouncilJournalEvent::TaskCompleted(event) => {
                self.transport.publish_task_completed(event).await
            }
            CouncilJournalEvent::TaskFailed(event) => {
                self.transport.publish_task_failed(event).await
            }
            CouncilJournalEvent::DeliberationCompleted(event) => {
                self.transport.publish_deliberation_completed(event).await
            }
            CouncilJournalEvent::PhaseChanged(event) => {
                self.transport.publish_phase_changed(event).await
            }
            CouncilJournalEvent::SnapshotImported(_)
            | CouncilJournalEvent::CouncilRegistered(_)
            | CouncilJournalEvent::CouncilReplaced(_)
            | CouncilJournalEvent::CouncilDeleted(_)
            | CouncilJournalEvent::AgentRegistered(_)
            | CouncilJournalEvent::AgentUnregistered(_)
            | CouncilJournalEvent::ContractRegistered(_)
            | CouncilJournalEvent::ContractDeleted(_)
            | CouncilJournalEvent::DeliberationSnapshotSaved(_)
            | CouncilJournalEvent::StatisticsRecorded(_) => Ok(()),
        }
    }
}

/// The span one journal fact is forwarded in.
///
/// A fact sealed with a trace is forwarded in a span parented on the span that
/// produced it, so the transport publishes it in that trace. A fact without
/// one (every record written before traces were kept) gets no span, and the
/// transport keeps its own fallback: a generated `traceparent`, as before.
fn forward_span(trace: Option<&TraceContext>) -> tracing::Span {
    let Some(trace) = trace else {
        return tracing::Span::none();
    };
    let span = tracing::info_span!("council.journal.forward", trace_id = trace.trace_id());
    if let Some(parent) = remote_parent(trace) {
        // `LayerNotFound` and `SpanDisabled` mean there is no bridge or the
        // span is filtered out: no OpenTelemetry trace to continue, and the
        // transport falls back to a generated header.
        if let Err(SetParentError::AlreadyStarted) = span.set_parent(parent) {
            tracing::warn!(
                "council forward span did not adopt its sealed trace; the fact will be \
                 published in another trace"
            );
        }
    }
    span
}

fn remote_parent(trace: &TraceContext) -> Option<opentelemetry::Context> {
    use opentelemetry::trace::{
        SpanContext, SpanId, TraceContextExt as _, TraceFlags, TraceId, TraceState,
    };
    let context = SpanContext::new(
        TraceId::from_hex(trace.trace_id()).ok()?,
        SpanId::from_hex(trace.span_id()).ok()?,
        TraceFlags::new(u8::from_str_radix(trace.flags(), 16).ok()?),
        true,
        TraceState::default(),
    );
    context
        .is_valid()
        .then(|| opentelemetry::Context::new().with_remote_span_context(context))
}
