//! [`OtlpExportMetrics`] — what the OTLP span exporter failed to deliver.
//!
//! The exporter is installed with the tracing subscriber, before the
//! composition root builds the Prometheus registry, so these counters
//! are created unregistered and handed to the registry later through
//! [`PrometheusMetricsRecorder::register_otlp_export`]. A process without
//! `MADE_OTLP_ENDPOINT` never creates them, so its `/metrics` output is
//! unchanged.
//!
//! [`PrometheusMetricsRecorder::register_otlp_export`]:
//!     super::PrometheusMetricsRecorder::register_otlp_export

use made_core::error::DomainError;
use prometheus::{IntCounter, Registry};

use super::metric_registration::metrics_error;

/// Counters for failed OTLP span exports. Clones share the same values.
#[derive(Clone, Debug)]
pub struct OtlpExportMetrics {
    failed_exports: IntCounter,
    dropped_spans: IntCounter,
}

impl OtlpExportMetrics {
    /// Define the counters, not yet attached to any registry.
    ///
    /// # Errors
    ///
    /// Returns a [`DomainError::InvariantViolated`] if a counter
    /// definition is malformed — a wiring bug.
    pub fn new() -> Result<Self, DomainError> {
        let failed_exports = IntCounter::new(
            "made_otel_export_failures_total",
            "OTLP span export calls that failed; their spans are lost.",
        )
        .map_err(|err| metrics_error(&err))?;
        let dropped_spans = IntCounter::new(
            "made_otel_spans_dropped_total",
            "Spans lost because the OTLP export carrying them failed.",
        )
        .map_err(|err| metrics_error(&err))?;
        Ok(Self {
            failed_exports,
            dropped_spans,
        })
    }

    /// Count one failed export call that carried `spans` spans.
    pub fn record_failed_export(&self, spans: usize) {
        self.failed_exports.inc();
        self.dropped_spans
            .inc_by(u64::try_from(spans).unwrap_or(u64::MAX));
    }

    /// Failed export calls so far.
    #[must_use]
    pub fn failed_exports(&self) -> u64 {
        self.failed_exports.get()
    }

    /// Spans lost in failed exports so far.
    #[must_use]
    pub fn dropped_spans(&self) -> u64 {
        self.dropped_spans.get()
    }

    pub(super) fn register(&self, registry: &Registry) -> Result<(), DomainError> {
        registry
            .register(Box::new(self.failed_exports.clone()))
            .map_err(|err| metrics_error(&err))?;
        registry
            .register(Box::new(self.dropped_spans.clone()))
            .map_err(|err| metrics_error(&err))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_export_counts_the_call_and_its_spans() {
        let metrics = OtlpExportMetrics::new().unwrap();
        metrics.record_failed_export(3);
        metrics.record_failed_export(2);
        assert_eq!(metrics.failed_exports(), 2);
        assert_eq!(metrics.dropped_spans(), 5);
    }

    #[test]
    fn clones_share_the_counters() {
        let metrics = OtlpExportMetrics::new().unwrap();
        metrics.clone().record_failed_export(1);
        assert_eq!(metrics.failed_exports(), 1);
    }

    #[test]
    fn registering_twice_on_one_registry_is_refused() {
        let registry = Registry::new();
        let metrics = OtlpExportMetrics::new().unwrap();
        metrics.register(&registry).unwrap();
        assert!(metrics.register(&registry).is_err());
    }
}
