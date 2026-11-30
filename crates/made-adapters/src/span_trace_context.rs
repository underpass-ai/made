//! The current `tracing` span's trace, as a domain [`TraceContext`].
//!
//! Read with `tracing::Span::current().context()`, not
//! `opentelemetry::Context::current()`: MADE installs the bridge with context
//! activation turned off, so the OpenTelemetry "current" context stays empty
//! while a `tracing` span is entered. Asking the span itself builds its
//! OpenTelemetry context on demand.
//!
//! Without the `otel` feature there is no bridge, so no span has a trace.

use made_core::value_objects::TraceContext;

/// The current span's trace context, when it has a valid one.
#[cfg(feature = "otel")]
pub(crate) fn current_span_trace_context() -> Option<TraceContext> {
    use opentelemetry::trace::TraceContextExt as _;
    use tracing_opentelemetry::OpenTelemetrySpanExt as _;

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

/// Without the OpenTelemetry bridge no span has a trace context.
#[cfg(not(feature = "otel"))]
pub(crate) fn current_span_trace_context() -> Option<TraceContext> {
    None
}
