use crate::entities::{CouncilJournalEvent, CouncilJournalRecord};
use crate::error::DomainError;
use crate::value_objects::{
    AuthorizationEvidence, CouncilJournalConsumer, CouncilJournalLease, CouncilJournalPageLimit,
    CouncilJournalPosition, DurationMs, TraceContext,
};
use async_trait::async_trait;
use time::OffsetDateTime;

/// Council delivery is independent of ceremony delivery. Immutable publication
/// ids deduplicate append; external consumers deduplicate effects by record
/// identity because a crash before acknowledgement causes redelivery.
#[async_trait]
pub trait CouncilJournalPort: Send + Sync {
    /// Publication events require their original stable EventId. Reusing it
    /// with different content refuses without changing storage.
    async fn publish(
        &self,
        event: CouncilJournalEvent,
    ) -> Result<CouncilJournalRecord, DomainError>;
    async fn publish_authorized(
        &self,
        event: CouncilJournalEvent,
        authorization: Option<AuthorizationEvidence>,
    ) -> Result<CouncilJournalRecord, DomainError> {
        if authorization.is_some() {
            return Err(DomainError::InvariantViolated {
                reason: "council journal adapter cannot persist authorization evidence",
            });
        }
        self.publish(event).await
    }
    /// Append a fact together with the trace it was produced in, so a later
    /// forwarder can continue that trace. An adapter that cannot keep a trace
    /// appends the fact without it: losing a trace never loses the fact.
    async fn publish_traced(
        &self,
        event: CouncilJournalEvent,
        trace: Option<TraceContext>,
    ) -> Result<CouncilJournalRecord, DomainError> {
        let _ = trace;
        self.publish(event).await
    }
    async fn read(
        &self,
        after: Option<CouncilJournalPosition>,
        limit: CouncilJournalPageLimit,
    ) -> Result<Vec<CouncilJournalRecord>, DomainError>;
    async fn position(
        &self,
        consumer: &CouncilJournalConsumer,
    ) -> Result<Option<CouncilJournalPosition>, DomainError>;
    async fn lease(
        &self,
        consumer: &CouncilJournalConsumer,
        now: OffsetDateTime,
        duration: DurationMs,
    ) -> Result<Option<CouncilJournalLease>, DomainError>;
    /// Atomically advance and release. Expired, replaced, fabricated or already
    /// released leases cannot advance or interfere with a subsequent worker.
    async fn acknowledge(
        &self,
        lease: &CouncilJournalLease,
        through: CouncilJournalPosition,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn release(
        &self,
        lease: &CouncilJournalLease,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
}
