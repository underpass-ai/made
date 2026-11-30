use async_trait::async_trait;
use made_core::entities::CouncilJournalEvent;
use made_core::error::DomainError;
use made_core::events::{
    DeliberationCompletedEvent, PhaseChangedEvent, TaskCompletedEvent, TaskDispatchedEvent,
    TaskFailedEvent,
};
use made_core::ports::{CouncilJournalPort, MessagingPort};
use std::sync::Arc;

use crate::span_trace_context::current_span_trace_context;

/// Council messaging writes to its durable journal before any external delivery.
/// A separate leased consumer may forward these immutable facts to a broker.
///
/// Each fact is sealed with the trace of the span that produced it (with the
/// `otel` feature and a valid span context), so the forwarder publishes it in
/// that trace instead of starting a new one.
pub struct CouncilJournalMessaging {
    journal: Arc<dyn CouncilJournalPort>,
    immediate_transport: Option<Arc<dyn MessagingPort>>,
}
impl std::fmt::Debug for CouncilJournalMessaging {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CouncilJournalMessaging")
            .finish_non_exhaustive()
    }
}
impl CouncilJournalMessaging {
    #[must_use]
    pub fn new(journal: Arc<dyn CouncilJournalPort>) -> Self {
        Self {
            journal,
            immediate_transport: None,
        }
    }

    /// Optional synchronous embedded-host callback. The journal is committed
    /// first, so a failed or lost callback remains available for replay. This
    /// callback does not advance any consumer cursor; hosts that require
    /// durable delivery should use a leased publisher and deduplicate EventId.
    #[must_use]
    pub fn with_immediate_transport(mut self, transport: Arc<dyn MessagingPort>) -> Self {
        self.immediate_transport = Some(transport);
        self
    }
}
#[async_trait]
impl MessagingPort for CouncilJournalMessaging {
    async fn publish_task_dispatched(
        &self,
        event: &TaskDispatchedEvent,
    ) -> Result<(), DomainError> {
        self.journal
            .publish_traced(
                CouncilJournalEvent::TaskDispatched(event.clone()),
                current_span_trace_context(),
            )
            .await
            .map(drop)?;
        match &self.immediate_transport {
            Some(transport) => transport.publish_task_dispatched(event).await,
            None => Ok(()),
        }
    }
    async fn publish_task_completed(&self, event: &TaskCompletedEvent) -> Result<(), DomainError> {
        self.journal
            .publish_traced(
                CouncilJournalEvent::TaskCompleted(event.clone()),
                current_span_trace_context(),
            )
            .await
            .map(drop)?;
        match &self.immediate_transport {
            Some(transport) => transport.publish_task_completed(event).await,
            None => Ok(()),
        }
    }
    async fn publish_task_failed(&self, event: &TaskFailedEvent) -> Result<(), DomainError> {
        self.journal
            .publish_traced(
                CouncilJournalEvent::TaskFailed(event.clone()),
                current_span_trace_context(),
            )
            .await
            .map(drop)?;
        match &self.immediate_transport {
            Some(transport) => transport.publish_task_failed(event).await,
            None => Ok(()),
        }
    }
    async fn publish_deliberation_completed(
        &self,
        event: &DeliberationCompletedEvent,
    ) -> Result<(), DomainError> {
        self.journal
            .publish_traced(
                CouncilJournalEvent::DeliberationCompleted(event.clone()),
                current_span_trace_context(),
            )
            .await
            .map(drop)?;
        match &self.immediate_transport {
            Some(transport) => transport.publish_deliberation_completed(event).await,
            None => Ok(()),
        }
    }
    async fn publish_phase_changed(&self, event: &PhaseChangedEvent) -> Result<(), DomainError> {
        self.journal
            .publish_traced(
                CouncilJournalEvent::PhaseChanged(event.clone()),
                current_span_trace_context(),
            )
            .await
            .map(drop)?;
        match &self.immediate_transport {
            Some(transport) => transport.publish_phase_changed(event).await,
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::InMemoryCouncilJournal;
    use made_core::events::EventEnvelope;
    use made_core::value_objects::{CouncilJournalPageLimit, EventId, TaskId};

    fn phase() -> PhaseChangedEvent {
        PhaseChangedEvent::new(
            EventEnvelope::new(
                EventId::new("phase-1").unwrap(),
                time::OffsetDateTime::UNIX_EPOCH,
                "fixture",
                None,
            )
            .unwrap(),
            TaskId::new("task-1").unwrap(),
            "proposing",
            "reviewing",
        )
        .unwrap()
    }

    async fn sealed_trace(
        messaging: &CouncilJournalMessaging,
        journal: &InMemoryCouncilJournal,
    ) -> Option<made_core::value_objects::TraceContext> {
        messaging.publish_phase_changed(&phase()).await.unwrap();
        journal
            .read(None, CouncilJournalPageLimit::default())
            .await
            .unwrap()
            .remove(0)
            .trace()
            .cloned()
    }

    #[tokio::test]
    async fn a_fact_produced_outside_any_span_is_sealed_without_a_trace() {
        let journal = Arc::new(InMemoryCouncilJournal::new());
        let messaging = CouncilJournalMessaging::new(journal.clone());

        assert!(sealed_trace(&messaging, &journal).await.is_none());
    }

    #[cfg(feature = "otel")]
    #[tokio::test]
    async fn a_fact_is_sealed_with_the_span_that_produced_it() {
        use opentelemetry::trace::{TraceContextExt as _, TracerProvider as _};
        use opentelemetry_sdk::trace::SdkTracerProvider;
        use tracing::Instrument as _;
        use tracing_opentelemetry::OpenTelemetrySpanExt as _;
        use tracing_subscriber::layer::SubscriberExt as _;

        let provider = SdkTracerProvider::builder().build();
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(
                tracing_opentelemetry::layer()
                    .with_tracer(provider.tracer("council-journal-messaging-tests"))
                    .with_context_activation(false),
            ),
        );
        let journal = Arc::new(InMemoryCouncilJournal::new());
        let messaging = CouncilJournalMessaging::new(journal.clone());
        let span = tracing::info_span!("deliberate");
        let expected = span.context().span().span_context().clone();

        let sealed = sealed_trace(&messaging, &journal)
            .instrument(span)
            .await
            .expect("a fact produced in a span is sealed with its trace");

        assert_eq!(sealed.trace_id(), expected.trace_id().to_string());
        assert_eq!(sealed.span_id(), expected.span_id().to_string());
    }
}
