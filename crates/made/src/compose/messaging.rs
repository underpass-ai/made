//! The messaging phase of the composition root.
//!
//! Whether the application talks over NATS or to nobody is one
//! decision with one set of consequences: the port the use cases
//! publish through, the inbound subscriber that cannot be built until
//! the dispatch service exists, and the client handle the readiness
//! probe needs. They are wired here, together, so `compose` takes the
//! decision once and reads back three settled values.

use std::sync::Arc;

use made_adapters::config::ServiceConfig;
use made_adapters::nats::{
    NatsCeremonyEventTransport, NatsCeremonyRecoverySubscriber, NatsConfig, NatsMessaging,
    NatsTriggerSubscriber,
};
use made_adapters::noop::NoopMessaging;
use made_app::services::AutoDispatchService;
use made_app::usecases::RecoverCeremonyChildrenUseCase;
use made_core::ports::{CeremonyEventTransportPort, MessagingPort, MetricsRecorderPort};
use tracing::{info, warn};

use crate::ComposeError;

/// Factory closure that produces a [`NatsTriggerSubscriber`] once the
/// application's `AutoDispatchService` has been constructed.
type SubscriberFactory = Box<dyn FnOnce(Arc<AutoDispatchService>) -> NatsTriggerSubscriber>;
type CeremonyRecoveryFactory =
    Box<dyn FnOnce(Arc<RecoverCeremonyChildrenUseCase>) -> NatsCeremonyRecoverySubscriber>;

/// How long to wait for NATS to be reachable during startup.
///
/// Deployments bring NATS and MADE up together (compose,
/// Kubernetes, etc.). Failing fast on the first connection attempt
/// means any transient unavailability forces a restart; a bounded
/// retry is the production-correct behaviour.
const NATS_CONNECT_BUDGET: std::time::Duration = std::time::Duration::from_secs(30);

async fn connect_nats_with_retry(
    url: &str,
    total_budget: std::time::Duration,
) -> Result<async_nats::Client, ComposeError> {
    let deadline = std::time::Instant::now() + total_budget;
    let mut last_err: Option<async_nats::ConnectError> = None;
    while std::time::Instant::now() < deadline {
        match async_nats::ConnectOptions::new()
            .event_callback(|event| async move { log_nats_event(&event) })
            .connect(url)
            .await
        {
            Ok(client) => return Ok(client),
            Err(err) => {
                tracing::warn!(url, error = %err, "nats not ready yet; retrying");
                last_err = Some(err);
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
    Err(ComposeError::NatsConnect(last_err.unwrap_or_else(|| {
        // Unreachable: the loop exits only after at least one attempt.
        panic!("nats connect budget elapsed with no error recorded")
    })))
}

/// Log a NATS connection event at the level an operator filters on.
///
/// `async_nats` reports every event at `INFO` under its own target, so a
/// `warn` filter hid a lost connection while `/readyz` already failed.
/// Losing the connection, failing to restore it and server trouble are
/// `WARN`; regaining it and an orderly drain or close are `INFO`.
fn log_nats_event(event: &async_nats::Event) {
    use async_nats::Event;
    match event {
        Event::Connected => info!(event = %event, "nats connection established"),
        Event::Draining | Event::Closed => info!(event = %event, "nats connection closing"),
        Event::Disconnected => warn!(event = %event, "nats connection lost; reconnecting"),
        Event::ClientError(_) | Event::ServerError(_) => {
            warn!(event = %event, "nats connection error");
        }
        Event::LameDuckMode | Event::SlowConsumer(_) => {
            warn!(event = %event, "nats connection degraded");
        }
    }
}

/// Everything `compose` needs out of the messaging wiring phase:
/// the port implementation that use cases talk through, a factory
/// for the inbound subscriber, and — when NATS is wired — a handle
/// to the live client so the health endpoints can probe it.
pub(super) struct MessagingWiring {
    pub(super) port: Arc<dyn MessagingPort>,
    pub(super) subscriber_factory: Option<SubscriberFactory>,
    pub(super) ceremony_recovery_factory: Option<CeremonyRecoveryFactory>,
    pub(super) nats_client: Option<async_nats::Client>,
    pub(super) ceremony_transport: Option<Arc<dyn CeremonyEventTransportPort>>,
}

pub(super) async fn wire_messaging(
    cfg: &ServiceConfig,
    metrics: Arc<dyn MetricsRecorderPort>,
) -> Result<MessagingWiring, ComposeError> {
    if !cfg.nats_enabled {
        info!("nats disabled; using noop messaging");
        let port: Arc<dyn MessagingPort> = Arc::new(NoopMessaging::new());
        return Ok(MessagingWiring {
            port,
            subscriber_factory: None,
            ceremony_recovery_factory: None,
            nats_client: None,
            ceremony_transport: None,
        });
    }

    let nats_cfg = NatsConfig::new(&cfg.nats_url, &cfg.publish_prefix, &cfg.trigger_subject)?;
    let client = connect_nats_with_retry(&nats_cfg.url, NATS_CONNECT_BUDGET).await?;
    info!(url = nats_cfg.url.as_str(), "nats connected");

    let port: Arc<dyn MessagingPort> = Arc::new(
        NatsMessaging::new(client.clone(), nats_cfg.subjects.clone()).with_metrics(metrics),
    );

    let subjects = nats_cfg.subjects.clone();
    let ceremony_transport = Arc::new(NatsCeremonyEventTransport::new(
        client.clone(),
        subjects.clone(),
    ));
    let factory_client = client.clone();
    let subscriber_factory: SubscriberFactory =
        Box::new(move |dispatch| NatsTriggerSubscriber::new(factory_client, subjects, dispatch));
    let recovery_client = client.clone();
    let recovery_subjects = nats_cfg.subjects.clone();
    let ceremony_recovery_factory: CeremonyRecoveryFactory = Box::new(move |recover| {
        NatsCeremonyRecoverySubscriber::new(recovery_client, &recovery_subjects, recover)
    });

    Ok(MessagingWiring {
        port,
        subscriber_factory: Some(subscriber_factory),
        ceremony_recovery_factory: Some(ceremony_recovery_factory),
        nats_client: Some(client),
        ceremony_transport: Some(ceremony_transport),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use async_nats::{ClientError, Event, ServerError};

    use super::log_nats_event;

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

    /// The level `log_nats_event` used for `event`, read back from the log.
    fn logged_level(event: &Event) -> String {
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || log_nats_event(event));
        let line = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        let record: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(record["fields"]["event"], event.to_string());
        record["level"].as_str().unwrap().to_owned()
    }

    #[test]
    fn losing_the_connection_or_failing_to_restore_it_warns() {
        for event in [
            Event::Disconnected,
            Event::ClientError(ClientError::Other("nats: IO error".to_owned())),
            Event::ClientError(ClientError::MaxReconnects),
            Event::ServerError(ServerError::AuthorizationViolation),
            Event::LameDuckMode,
            Event::SlowConsumer(7),
        ] {
            assert_eq!(logged_level(&event), "WARN", "{event}");
        }
    }

    #[test]
    fn regaining_or_closing_the_connection_informs() {
        for event in [Event::Connected, Event::Draining, Event::Closed] {
            assert_eq!(logged_level(&event), "INFO", "{event}");
        }
    }
}
