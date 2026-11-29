//! NATS adapter.
//!
//! Two adapters live here: [`NatsMessaging`] publishes outbound
//! domain events, and [`NatsTriggerSubscriber`] consumes inbound
//! [`TriggerEvent`]s and hands them to the `AutoDispatchService`.
//!
//! Both honour the AsyncAPI contract in
//! `specs/asyncapi/made.asyncapi.yaml`: subjects under a
//! configurable prefix (default `made.*`), JSON payloads with the
//! envelope fields flattened at the root of each message.
//!
//! [`TriggerEvent`]: made_core::events::TriggerEvent

mod ceremony_event_transport;
mod ceremony_recovery_cursor;
mod ceremony_recovery_subscriber;
mod config;
mod messaging;
mod nats_publish_client;
mod nats_subjects;
mod subscriber;
mod trace_propagation;

pub use ceremony_event_transport::NatsCeremonyEventTransport;
pub use ceremony_recovery_subscriber::NatsCeremonyRecoverySubscriber;
pub use config::NatsConfig;
pub use messaging::NatsMessaging;
pub use nats_subjects::NatsSubjects;
pub use subscriber::NatsTriggerSubscriber;
