//! Exercise the production polling loop before transport composition.
#[path = "../src/councils/council_publisher_worker.rs"]
mod council_publisher_worker;

use async_trait::async_trait;
use council_publisher_worker::CouncilPublisherWorker;
use made_adapters::clock::SystemClock;
use made_adapters::memory::InMemoryCouncilJournal;
use made_app::usecases::PublishCouncilEventsUseCase;
use made_core::entities::CouncilJournalEvent;
use made_core::error::DomainError;
use made_core::events::{
    DeliberationCompletedEvent, EventEnvelope, PhaseChangedEvent, TaskCompletedEvent,
    TaskDispatchedEvent, TaskFailedEvent,
};
use made_core::ports::{CouncilJournalPort, MessagingPort};
use made_core::value_objects::{CouncilJournalConsumer, EventId, TaskId, TraceContext};
use opentelemetry::trace::{TraceContextExt as _, TracerProvider as _};
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SimpleSpanProcessor};
use std::sync::Mutex;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::{watch, Notify};
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use tracing_subscriber::layer::SubscriberExt as _;

struct RecoverableSink {
    calls: AtomicUsize,
    entered: Notify,
    hang: bool,
}
#[async_trait]
impl MessagingPort for RecoverableSink {
    async fn publish_phase_changed(&self, _: &PhaseChangedEvent) -> Result<(), DomainError> {
        let previous = self.calls.fetch_add(1, Ordering::SeqCst);
        self.entered.notify_one();
        if self.hang {
            std::future::pending::<()>().await;
        }
        if previous == 0 {
            Err(DomainError::InvariantViolated {
                reason: "transient transport failure",
            })
        } else {
            Ok(())
        }
    }
    async fn publish_task_dispatched(&self, _: &TaskDispatchedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_task_completed(&self, _: &TaskCompletedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_task_failed(&self, _: &TaskFailedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_deliberation_completed(
        &self,
        _: &DeliberationCompletedEvent,
    ) -> Result<(), DomainError> {
        unreachable!()
    }
}
async fn fixture(
    hang: bool,
) -> (
    Arc<InMemoryCouncilJournal>,
    Arc<RecoverableSink>,
    CouncilJournalConsumer,
    CouncilPublisherWorker,
) {
    let journal = Arc::new(InMemoryCouncilJournal::new());
    let event = PhaseChangedEvent::new(
        EventEnvelope::new(
            EventId::new("pending-before-host-start").unwrap(),
            time::OffsetDateTime::now_utc(),
            "worker-fixture",
            None,
        )
        .unwrap(),
        TaskId::new("task-1").unwrap(),
        "proposing",
        "reviewing",
    )
    .unwrap();
    journal
        .publish(CouncilJournalEvent::PhaseChanged(event))
        .await
        .unwrap();
    let sink = Arc::new(RecoverableSink {
        calls: AtomicUsize::new(0),
        entered: Notify::new(),
        hang,
    });
    let consumer = CouncilJournalConsumer::new("worker-test").unwrap();
    let worker = CouncilPublisherWorker::new(
        Arc::new(PublishCouncilEventsUseCase::new(
            journal.clone(),
            sink.clone(),
            Arc::new(SystemClock::new()),
        )),
        consumer.clone(),
    );
    (journal, sink, consumer, worker)
}
#[tokio::test]
async fn periodic_recovery_retries_without_new_event_or_broker_notification() {
    let (journal, sink, consumer, worker) = fixture(false).await;
    let (stop, stopped) = watch::channel(false);
    let handle = tokio::spawn(worker.run(stopped));
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if journal.position(&consumer).await.unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("polling must retry the existing event on its own");
    assert_eq!(sink.calls.load(Ordering::SeqCst), 2);
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), handle)
        .await
        .unwrap()
        .unwrap();
}
#[tokio::test]
async fn cooperative_stop_during_delivery_does_not_acknowledge_pending_event() {
    let (journal, sink, consumer, worker) = fixture(true).await;
    let (stop, stopped) = watch::channel(false);
    let handle = tokio::spawn(worker.run(stopped));
    tokio::time::timeout(Duration::from_secs(1), sink.entered.notified())
        .await
        .unwrap();
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), handle)
        .await
        .unwrap()
        .unwrap();
    assert!(journal.position(&consumer).await.unwrap().is_none());
    assert_eq!(sink.calls.load(Ordering::SeqCst), 1);
}

/// Records the trace of the span each forwarded fact is published in: the
/// context a NATS transport stamps on the outbound `traceparent`.
#[derive(Default)]
struct TraceRecordingSink {
    published: Mutex<Vec<Option<(String, String)>>>,
}
#[async_trait]
impl MessagingPort for TraceRecordingSink {
    async fn publish_phase_changed(&self, _: &PhaseChangedEvent) -> Result<(), DomainError> {
        let context = tracing::Span::current().context();
        let span = context.span();
        let span_context = span.span_context();
        self.published
            .lock()
            .unwrap()
            .push(span_context.is_valid().then(|| {
                (
                    span_context.trace_id().to_string(),
                    span_context.span_id().to_string(),
                )
            }));
        Ok(())
    }
    async fn publish_task_dispatched(&self, _: &TaskDispatchedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_task_completed(&self, _: &TaskCompletedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_task_failed(&self, _: &TaskFailedEvent) -> Result<(), DomainError> {
        unreachable!()
    }
    async fn publish_deliberation_completed(
        &self,
        _: &DeliberationCompletedEvent,
    ) -> Result<(), DomainError> {
        unreachable!()
    }
}

fn phase(id: &str) -> CouncilJournalEvent {
    CouncilJournalEvent::PhaseChanged(
        PhaseChangedEvent::new(
            EventEnvelope::new(
                EventId::new(id).unwrap(),
                time::OffsetDateTime::now_utc(),
                "worker-fixture",
                None,
            )
            .unwrap(),
            TaskId::new("task-1").unwrap(),
            "proposing",
            "reviewing",
        )
        .unwrap(),
    )
}

#[tokio::test]
async fn the_worker_forwards_each_fact_in_the_trace_it_was_sealed_with() {
    // Same bridge shape as production: context activation off.
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_span_processor(SimpleSpanProcessor::new(exporter.clone()))
        .build();
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::registry().with(
            tracing_opentelemetry::layer()
                .with_tracer(provider.tracer("council-worker-tests"))
                .with_context_activation(false),
        ),
    );

    let journal = Arc::new(InMemoryCouncilJournal::new());
    let sealed =
        TraceContext::parse("00-11111111111111111111111111111111-2222222222222222-01").unwrap();
    journal
        .publish_traced(phase("traced"), Some(sealed))
        .await
        .unwrap();
    journal
        .publish_traced(phase("historical"), None)
        .await
        .unwrap();
    let sink = Arc::new(TraceRecordingSink::default());
    let consumer = CouncilJournalConsumer::new("trace-worker").unwrap();
    let worker = CouncilPublisherWorker::new(
        Arc::new(PublishCouncilEventsUseCase::new(
            journal.clone(),
            sink.clone(),
            Arc::new(SystemClock::new()),
        )),
        consumer.clone(),
    );
    let (stop, stopped) = watch::channel(false);
    let handle = tokio::spawn(worker.run(stopped));
    tokio::time::timeout(Duration::from_secs(3), async {
        while sink.published.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the worker must forward both facts");
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), handle)
        .await
        .unwrap()
        .unwrap();

    let published = sink.published.lock().unwrap().clone();
    let (trace_id, span_id) = published[0].clone().expect("a sealed fact is traced");
    assert_eq!(trace_id, "11111111111111111111111111111111");
    let forward = exporter
        .get_finished_spans()
        .unwrap()
        .into_iter()
        .find(|span| span.name == "council.journal.forward")
        .expect("the forward span must be exported");
    assert_eq!(
        format!("{:016x}", forward.parent_span_id),
        "2222222222222222",
        "the forward span hangs off the span that produced the fact"
    );
    assert_eq!(
        span_id,
        forward.span_context.span_id().to_string(),
        "the published context names the exported forward span"
    );
    assert_eq!(
        published[1], None,
        "a record without a trace is forwarded outside any trace, as before"
    );
}
