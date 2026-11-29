//! Metrics adapters.
//!
//! A Prometheus-backed implementation of `MetricsRecorderPort`. Always
//! available (the `/metrics` endpoint is not feature-gated), holding an
//! explicit registry rather than a global recorder.

mod capacity_observations;
mod ceremony_concurrency_metrics;
mod metric_registration;
mod otlp_export_metrics;
mod prometheus_recorder;
mod prometheus_snapshot;

pub use capacity_observations::{CapacityObservations, CapacitySnapshot};
pub use otlp_export_metrics::OtlpExportMetrics;
pub use prometheus_recorder::PrometheusMetricsRecorder;
