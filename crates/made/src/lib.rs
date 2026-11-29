//! Composition root for MADE.
//!
//! The binary entry point (`src/main.rs`) is kept tiny: it installs
//! tracing, calls [`compose`] to wire every adapter, then runs the
//! resulting [`Application`]. All wiring logic lives here so it can
//! be unit-tested without starting a server.

mod agentic_system_handles;
mod application;
pub mod compose;
mod compose_error;
mod councils;
pub mod health;
mod host_delivery_handles;
mod integrator_loop_handles;
pub mod maintenance;
pub mod runtime;
pub mod seeding;
pub mod telemetry;
pub mod workers;

pub use agentic_system_handles::AgenticSystemHandles;
pub use application::Application;
pub use compose::{compose, compose_with_otlp_export};
pub use compose_error::ComposeError;
pub use health::{router as health_router, HealthState};
pub use host_delivery_handles::HostDeliveryHandles;
pub use integrator_loop_handles::IntegratorLoopHandles;
pub use runtime::serve;
pub use telemetry::{init_tracing, TelemetryGuard};
