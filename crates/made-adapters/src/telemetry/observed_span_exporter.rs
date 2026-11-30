//! [`ObservedSpanExporter`] — makes lost spans visible.
//!
//! The batch processor drops a batch whose export failed. The SDK logs
//! one `opentelemetry_sdk` error per failed batch; this wrapper adds what
//! an operator alerts on: the `made_otel_*` counters on `/metrics`, a
//! rate-limited `WARN` in MADE's own words, and an `INFO` when exports
//! succeed again.
//!
//! Its log lines come from inside the exporter. The subscriber keeps
//! them out of the OpenTelemetry layer (see `telemetry::exports_as_span`)
//! so a failing export never feeds the pipeline that is failing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{SpanData, SpanExporter};
use opentelemetry_sdk::Resource;

use super::export_failure_warning::ExportFailureWarning;
use crate::metrics::OtlpExportMetrics;

/// At most one export-failure warning per this interval.
const WARNING_INTERVAL: Duration = Duration::from_mins(1);

/// A [`SpanExporter`] that counts and reports the failures of `inner`.
pub(super) struct ObservedSpanExporter<E> {
    inner: E,
    metrics: OtlpExportMetrics,
    warning: Mutex<ExportFailureWarning>,
    failing: AtomicBool,
}

impl<E> ObservedSpanExporter<E> {
    pub(super) fn new(inner: E, metrics: OtlpExportMetrics) -> Self {
        Self {
            inner,
            metrics,
            warning: Mutex::new(ExportFailureWarning::new(WARNING_INTERVAL)),
            failing: AtomicBool::new(false),
        }
    }
}

impl<E: std::fmt::Debug> std::fmt::Debug for ObservedSpanExporter<E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ObservedSpanExporter")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<E: SpanExporter> SpanExporter for ObservedSpanExporter<E> {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        let spans = batch.len();
        let result = self.inner.export(batch).await;
        match &result {
            Ok(()) => {
                if self.failing.swap(false, Ordering::Relaxed) {
                    tracing::info!("otlp span export recovered");
                }
            }
            Err(error) => {
                self.failing.store(true, Ordering::Relaxed);
                self.metrics.record_failed_export(spans);
                let due = self
                    .warning
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .record(spans, Instant::now());
                if let Some(tally) = due {
                    tracing::warn!(
                        error = %error,
                        failed_exports = tally.failed_exports,
                        dropped_spans = tally.dropped_spans,
                        interval_secs = WARNING_INTERVAL.as_secs(),
                        "otlp span export failed; spans dropped (at most one warning per interval, \
                         totals in made_otel_export_failures_total and made_otel_spans_dropped_total)"
                    );
                }
            }
        }
        result
    }

    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.inner.shutdown_with_timeout(timeout)
    }

    fn shutdown(&self) -> OTelSdkResult {
        self.inner.shutdown()
    }

    fn force_flush(&self) -> OTelSdkResult {
        self.inner.force_flush()
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.inner.set_resource(resource);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use opentelemetry::trace::{Span as _, Tracer as _, TracerProvider as _};
    use opentelemetry::KeyValue;
    use opentelemetry_sdk::error::OTelSdkError;
    use opentelemetry_sdk::trace::{SdkTracerProvider, SimpleSpanProcessor};
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    /// Inner exporter double: fails or succeeds on demand and records what
    /// the wrapper forwarded to it.
    #[derive(Clone, Debug, Default)]
    struct Recording {
        fail: Arc<AtomicBool>,
        exported: Arc<Mutex<usize>>,
        seen: Arc<Mutex<Vec<SpanData>>>,
        resource: Arc<Mutex<Option<Resource>>>,
        flushed: Arc<AtomicBool>,
        shut_down: Arc<AtomicBool>,
    }

    impl SpanExporter for Recording {
        async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
            *self.exported.lock().unwrap() += batch.len();
            self.seen.lock().unwrap().extend(batch);
            if self.fail.load(Ordering::Relaxed) {
                Err(OTelSdkError::InternalFailure(
                    "collector unreachable".into(),
                ))
            } else {
                Ok(())
            }
        }

        fn shutdown_with_timeout(&self, _timeout: Duration) -> OTelSdkResult {
            self.shut_down.store(true, Ordering::Relaxed);
            Ok(())
        }

        fn force_flush(&self) -> OTelSdkResult {
            self.flushed.store(true, Ordering::Relaxed);
            Ok(())
        }

        fn set_resource(&mut self, resource: &Resource) {
            *self.resource.lock().unwrap() = Some(resource.clone());
        }
    }

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Captured {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    fn provider(inner: &Recording, metrics: &OtlpExportMetrics) -> SdkTracerProvider {
        SdkTracerProvider::builder()
            .with_span_processor(SimpleSpanProcessor::new(ObservedSpanExporter::new(
                inner.clone(),
                metrics.clone(),
            )))
            .with_resource(
                Resource::builder()
                    .with_attributes([KeyValue::new("service.name", "made-test")])
                    .build(),
            )
            .build()
    }

    fn end_spans(provider: &SdkTracerProvider, count: usize) {
        let tracer = provider.tracer("test");
        for _ in 0..count {
            tracer.start("work").end();
        }
    }

    /// The tests of this module run one at a time. `tracing` caches each
    /// callsite's interest across every live subscriber: a test hitting
    /// the warning callsite with no subscriber, or with one that filters
    /// this module out, while another installs its own can leave the
    /// callsite disabled for the one asserting on the log.
    static SUBSCRIBER: Mutex<()> = Mutex::new(());

    fn one_subscriber_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        SUBSCRIBER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn capture_logs() -> (Captured, tracing::subscriber::DefaultGuard) {
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::INFO)
            .with_writer(move || writer.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        tracing::callsite::rebuild_interest_cache();
        (captured, guard)
    }

    #[test]
    fn failed_exports_are_counted_with_their_spans() {
        let _serial = one_subscriber_at_a_time();
        let inner = Recording::default();
        inner.fail.store(true, Ordering::Relaxed);
        let metrics = OtlpExportMetrics::new().unwrap();
        let provider = provider(&inner, &metrics);

        end_spans(&provider, 3);

        assert_eq!(*inner.exported.lock().unwrap(), 3);
        assert_eq!(metrics.failed_exports(), 3);
        assert_eq!(metrics.dropped_spans(), 3);
    }

    #[test]
    fn successful_exports_count_nothing() {
        let _serial = one_subscriber_at_a_time();
        let inner = Recording::default();
        let metrics = OtlpExportMetrics::new().unwrap();
        let provider = provider(&inner, &metrics);

        end_spans(&provider, 2);

        assert_eq!(*inner.exported.lock().unwrap(), 2);
        assert_eq!(metrics.failed_exports(), 0);
    }

    #[test]
    fn a_failure_warns_once_per_interval_then_recovery_is_logged() {
        let _serial = one_subscriber_at_a_time();
        let (logs, _guard) = capture_logs();
        let inner = Recording::default();
        inner.fail.store(true, Ordering::Relaxed);
        let metrics = OtlpExportMetrics::new().unwrap();
        let provider = provider(&inner, &metrics);

        end_spans(&provider, 4);
        inner.fail.store(false, Ordering::Relaxed);
        end_spans(&provider, 1);

        let text = logs.text();
        let warnings: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("\"level\":\"WARN\""))
            .collect();
        assert_eq!(warnings.len(), 1, "one warning per interval: {text}");
        assert!(warnings[0].contains("otlp span export failed; spans dropped"));
        assert!(warnings[0].contains("collector unreachable"));
        assert!(warnings[0].contains("\"dropped_spans\":1"));
        assert!(text.contains("otlp span export recovered"), "{text}");
        assert_eq!(metrics.failed_exports(), 4);
    }

    #[test]
    fn resource_flush_and_shutdown_reach_the_inner_exporter() {
        let _serial = one_subscriber_at_a_time();
        let inner = Recording::default();
        let metrics = OtlpExportMetrics::new().unwrap();
        let provider = provider(&inner, &metrics);

        provider.shutdown().unwrap();
        // The simple processor does not forward flushes; ask the wrapper.
        ObservedSpanExporter::new(inner.clone(), metrics)
            .force_flush()
            .unwrap();

        let resource = inner
            .resource
            .lock()
            .unwrap()
            .clone()
            .expect("resource set");
        assert_eq!(
            resource
                .get(&opentelemetry::Key::new("service.name"))
                .map(|value| value.to_string()),
            Some("made-test".to_owned())
        );
        assert!(inner.flushed.load(Ordering::Relaxed));
        assert!(inner.shut_down.load(Ordering::Relaxed));
    }

    /// Export a child span inside an entered parent, with the inner
    /// exporter failing, and return the events recorded on the parent.
    /// The simple processor exports on the calling thread, so the failure
    /// warning fires while the parent is still the current span.
    fn parent_events_after_failed_child(filtered: bool) -> Vec<String> {
        let inner = Recording::default();
        inner.fail.store(true, Ordering::Relaxed);
        let metrics = OtlpExportMetrics::new().unwrap();
        let provider = provider(&inner, &metrics);
        let run = || {
            // Spans of this module are kept out of the bridge, so the
            // application spans name a target of their own.
            let parent = tracing::info_span!(target: "made_app::deliberate", "parent");
            let _entered = parent.enter();
            tracing::info_span!(target: "made_app::deliberate", "child").in_scope(|| {});
        };
        let tracer = provider.tracer("test");
        if filtered {
            // The production bridge, filter included.
            let layer = super::super::bridge_layer(tracer);
            tracing::subscriber::with_default(tracing_subscriber::registry().with(layer), run);
        } else {
            let bridge = tracing_opentelemetry::layer()
                .with_tracer(tracer)
                .with_context_activation(false);
            tracing::subscriber::with_default(tracing_subscriber::registry().with(bridge), run);
        }
        let seen = inner.seen.lock().unwrap();
        let parent = seen
            .iter()
            .find(|span| span.name == "parent")
            .expect("parent span exported");
        parent
            .events
            .iter()
            .map(|event| event.name.to_string())
            .collect()
    }

    #[test]
    fn the_failure_warning_is_not_recorded_on_the_span_being_exported() {
        let _serial = one_subscriber_at_a_time();
        // Without the subscriber's filter the warning lands on the parent
        // span and would be shipped by the exporter that just failed.
        let unfiltered = parent_events_after_failed_child(false);
        assert!(
            unfiltered
                .iter()
                .any(|name| name.contains("otlp span export failed")),
            "control: the unfiltered bridge records the warning: {unfiltered:?}"
        );

        let filtered = parent_events_after_failed_child(true);
        assert!(
            filtered
                .iter()
                .all(|name| !name.contains("otlp span export")),
            "{filtered:?}"
        );
    }
}
