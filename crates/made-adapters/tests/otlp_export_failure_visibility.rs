//! Integration test: with `MADE_OTLP_ENDPOINT` pointing at a collector
//! that is not there, the spans `init_otlp_tracing` fails to ship are
//! visible — a `WARN` in MADE's log and the `made_otel_*` counters.
//!
//! Owns its own integration-test binary: `init_otlp_tracing` installs the
//! global subscriber and tracer provider, once per process.

#![cfg(feature = "otel")]

use std::io::Write;
use std::sync::{Arc, Mutex};

use made_adapters::metrics::PrometheusMetricsRecorder;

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

/// A local port nothing listens on: bind, read the port, release it.
fn closed_endpoint() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spans_lost_to_an_unreachable_collector_are_logged_and_counted() {
    // This binary has a single test: nothing else reads the environment.
    std::env::set_var("MADE_OTLP_ENDPOINT", closed_endpoint());
    let captured = Captured::default();
    let writer = captured.clone();
    let guard =
        made_adapters::telemetry::init_otlp_tracing("made-test", "0.0.0", "info", move || {
            writer.clone()
        })
        .unwrap();
    let export_metrics = guard
        .otlp_export_metrics()
        .expect("an endpoint wires the export counters")
        .clone();
    let recorder = PrometheusMetricsRecorder::new().unwrap();
    recorder.register_otlp_export(&export_metrics).unwrap();
    assert!(recorder
        .render()
        .unwrap()
        .contains("made_otel_export_failures_total 0"));

    tracing::info_span!("deliberate").in_scope(|| tracing::info!("working"));
    // Shutdown flushes the batch, so the failed export happens here.
    tokio::task::spawn_blocking(move || drop(guard))
        .await
        .unwrap();

    let log = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
    let warning = log
        .lines()
        .find(|line| line.contains("otlp span export failed; spans dropped"))
        .unwrap_or_else(|| panic!("no export warning in:\n{log}"));
    assert!(warning.contains("\"level\":\"WARN\""), "{warning}");
    assert!(warning.contains("\"dropped_spans\":1"), "{warning}");

    assert_eq!(export_metrics.failed_exports(), 1);
    assert_eq!(export_metrics.dropped_spans(), 1);
    let text = recorder.render().unwrap();
    assert!(text.contains("made_otel_export_failures_total 1"), "{text}");
    assert!(text.contains("made_otel_spans_dropped_total 1"), "{text}");
}
