//! Shared OTLP exporter initialization for MADE process hosts.

use anyhow::{Context as _, Result};
use opentelemetry::global;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{WithExportConfig as _, WithTonicConfig as _};
use opentelemetry_sdk::{propagation::TraceContextPropagator, trace::SdkTracerProvider, Resource};
use opentelemetry_semantic_conventions as sc;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::{
    fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer as _,
};

use crate::metrics::OtlpExportMetrics;
use observed_span_exporter::ObservedSpanExporter;

mod export_failure_warning;
mod failure_tally;
mod observed_span_exporter;

/// Owns the tracer provider so process shutdown flushes buffered spans.
#[must_use]
pub struct TelemetryGuard {
    provider: Option<SdkTracerProvider>,
    export_metrics: Option<OtlpExportMetrics>,
}

impl TelemetryGuard {
    fn noop() -> Self {
        Self {
            provider: None,
            export_metrics: None,
        }
    }

    /// Failure counters of the wired OTLP exporter, for the composition
    /// root to expose on `/metrics`. `None` without `MADE_OTLP_ENDPOINT`.
    #[must_use]
    pub fn otlp_export_metrics(&self) -> Option<&OtlpExportMetrics> {
        self.export_metrics.as_ref()
    }
}

impl std::fmt::Debug for TelemetryGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TelemetryGuard").finish()
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        if let Some(provider) = self.provider.take() {
            let _ = provider.shutdown();
        }
    }
}

/// Install JSON tracing and, when `MADE_OTLP_ENDPOINT` is present, the shared
/// OTLP/gRPC exporter with the MADE mTLS environment contract.
pub fn init_otlp_tracing<W>(
    service_name: &'static str,
    service_version: &'static str,
    default_filter: &'static str,
    writer: W,
) -> Result<TelemetryGuard>
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    global::set_text_map_propagator(TraceContextPropagator::new());
    let fmt_layer = fmt::layer().json().with_writer(writer);

    let Some(endpoint) = read_env("MADE_OTLP_ENDPOINT") else {
        tracing_subscriber::registry()
            .with(env_filter(default_filter, false))
            .with(fmt_layer)
            .init();
        return Ok(TelemetryGuard::noop());
    };

    let mut exporter_builder = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(endpoint.clone());
    let mtls = if let Some(tls) = otlp_client_tls_from_env()? {
        exporter_builder = exporter_builder.with_tls_config(tls);
        true
    } else {
        false
    };
    let export_metrics = OtlpExportMetrics::new()?;
    let exporter = ObservedSpanExporter::new(exporter_builder.build()?, export_metrics.clone());
    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(
            Resource::builder()
                .with_attributes([
                    opentelemetry::KeyValue::new(sc::resource::SERVICE_NAME, service_name),
                    opentelemetry::KeyValue::new(sc::resource::SERVICE_VERSION, service_version),
                ])
                .build(),
        )
        .build();
    global::set_tracer_provider(provider.clone());
    tracing_subscriber::registry()
        .with(env_filter(default_filter, true))
        .with(fmt_layer)
        .with(bridge_layer(provider.tracer(service_name)))
        .init();
    tracing::info!(endpoint, mtls, "otlp exporter wired");
    Ok(TelemetryGuard {
        provider: Some(provider),
        export_metrics: Some(export_metrics),
    })
}

/// `RUST_LOG` when set; otherwise the host's default directives. With an
/// exporter wired, the defaults also let the exporter's health through
/// (MADE's own export warnings and the SDK's errors), so a host whose
/// default filter only names its own crates still hears that its spans
/// are being lost.
fn env_filter(default_filter: &str, otlp: bool) -> EnvFilter {
    EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_directives(default_filter, otlp)))
}

fn default_directives(default_filter: &str, otlp: bool) -> String {
    if otlp {
        format!(
            "{default_filter},{}=info,opentelemetry=info",
            module_path!()
        )
    } else {
        default_filter.to_owned()
    }
}

/// The `tracing` → OpenTelemetry bridge MADE installs: context
/// activation off (a handler adopts the caller's parent before the span
/// starts) and the exporter's own diagnostics kept out.
fn bridge_layer<S>(tracer: opentelemetry_sdk::trace::Tracer) -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'span> tracing_subscriber::registry::LookupSpan<'span>,
{
    tracing_opentelemetry::layer()
        .with_tracer(tracer)
        .with_context_activation(false)
        .with_filter(filter_fn(|metadata| exports_as_span(metadata.target())))
}

/// Whether spans and events from `target` may reach the OpenTelemetry
/// layer. The SDK's, the OTLP exporter's and MADE's own exporter
/// diagnostics stay in the log: recorded as span data they would be
/// shipped by the exporter they are complaining about.
fn exports_as_span(target: &str) -> bool {
    !(target.starts_with("opentelemetry") || target.starts_with(module_path!()))
}

fn otlp_client_tls_from_env(
) -> Result<Option<opentelemetry_otlp::tonic_types::transport::ClientTlsConfig>> {
    use opentelemetry_otlp::tonic_types::transport::{Certificate, ClientTlsConfig, Identity};

    let (Some(ca), Some(cert), Some(key)) = (
        read_env("MADE_OTLP_TLS_CA_PATH"),
        read_env("MADE_OTLP_TLS_CERT_PATH"),
        read_env("MADE_OTLP_TLS_KEY_PATH"),
    ) else {
        return Ok(None);
    };
    let ca_pem = std::fs::read(&ca).with_context(|| format!("reading OTLP CA {ca}"))?;
    let cert_pem = std::fs::read(&cert).with_context(|| format!("reading OTLP cert {cert}"))?;
    let key_pem = std::fs::read(&key).with_context(|| format!("reading OTLP key {key}"))?;
    let mut tls = ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(ca_pem))
        .identity(Identity::from_pem(cert_pem, key_pem));
    if let Some(domain) = read_env("MADE_OTLP_TLS_DOMAIN_NAME") {
        tls = tls.domain_name(domain);
    }
    Ok(Some(tls))
}

fn read_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use opentelemetry::trace::{
        SpanContext, SpanId, TraceContextExt as _, TraceFlags, TraceId, TraceState,
        TracerProvider as _,
    };
    use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SimpleSpanProcessor};
    use tracing_opentelemetry::OpenTelemetrySpanExt as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::{bridge_layer, default_directives, exports_as_span};

    #[test]
    fn the_filtered_bridge_still_adopts_a_remote_parent() {
        // `link_span_to_metadata` and the NATS trigger path reach the
        // bridge by downcast; the target filter wraps it and must not hide
        // it, or every incoming trace would export as an orphan.
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_span_processor(SimpleSpanProcessor::new(exporter.clone()))
            .build();
        let remote = SpanContext::new(
            TraceId::from_hex("0af7651916cd43dd8448eb211c80319c").unwrap(),
            SpanId::from_hex("b7ad6b7169203331").unwrap(),
            TraceFlags::SAMPLED,
            true,
            TraceState::default(),
        );
        let subscriber = tracing_subscriber::registry().with(bridge_layer(provider.tracer("test")));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(target: "made_app::deliberate", "adopted");
            span.set_parent(opentelemetry::Context::new().with_remote_span_context(remote))
                .expect("the bridge is reachable through the filter");
            span.in_scope(|| {});
        });

        let spans = exporter.get_finished_spans().unwrap();
        let adopted = spans
            .iter()
            .find(|span| span.name == "adopted")
            .expect("span exported");
        assert_eq!(
            format!("{:032x}", adopted.span_context.trace_id()),
            "0af7651916cd43dd8448eb211c80319c"
        );
        assert_eq!(
            format!("{:016x}", adopted.parent_span_id),
            "b7ad6b7169203331"
        );
    }

    #[test]
    fn default_directives_let_exporter_health_through_only_with_otlp() {
        assert_eq!(default_directives("made_mcp=info", false), "made_mcp=info");
        let with_otlp = default_directives("made_mcp=info", true);
        assert_eq!(
            with_otlp,
            "made_mcp=info,made_adapters::telemetry=info,opentelemetry=info"
        );
        assert!(tracing_subscriber::EnvFilter::try_new(with_otlp).is_ok());
    }

    #[test]
    fn exporter_diagnostics_never_become_span_data() {
        for target in [
            "opentelemetry",
            "opentelemetry_sdk",
            "opentelemetry-otlp",
            "made_adapters::telemetry",
            "made_adapters::telemetry::observed_span_exporter",
        ] {
            assert!(!exports_as_span(target), "{target}");
        }
    }

    #[test]
    fn application_spans_still_reach_the_exporter() {
        for target in [
            "made",
            "made_app::usecases::deliberate",
            "made_adapters::nats",
        ] {
            assert!(exports_as_span(target), "{target}");
        }
    }
}
