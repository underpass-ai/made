use crate::entities::CouncilJournalEvent;
use crate::value_objects::{AuthorizationEvidence, CouncilJournalPosition, TraceContext};
use serde::{Deserialize, Serialize};

/// A durable council fact sealed at one position, returned unchanged on replay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CouncilJournalRecord {
    position: CouncilJournalPosition,
    event: CouncilJournalEvent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authorization: Option<AuthorizationEvidence>,
    /// The trace the fact was produced in, so a forwarder publishing it later
    /// continues that trace. Absent on records written before it was kept and
    /// on facts produced outside any trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trace: Option<TraceContext>,
}
impl CouncilJournalRecord {
    #[must_use]
    pub fn new(position: CouncilJournalPosition, event: CouncilJournalEvent) -> Self {
        Self {
            position,
            event,
            authorization: None,
            trace: None,
        }
    }
    #[must_use]
    pub fn authorized(
        position: CouncilJournalPosition,
        event: CouncilJournalEvent,
        authorization: AuthorizationEvidence,
    ) -> Self {
        Self {
            position,
            event,
            authorization: Some(authorization),
            trace: None,
        }
    }
    /// The same record, sealed with the trace its fact was produced in.
    #[must_use]
    pub fn with_trace(mut self, trace: Option<TraceContext>) -> Self {
        self.trace = trace;
        self
    }
    #[must_use]
    pub fn position(&self) -> CouncilJournalPosition {
        self.position
    }
    #[must_use]
    pub fn event(&self) -> &CouncilJournalEvent {
        &self.event
    }
    #[must_use]
    pub fn authorization(&self) -> Option<&AuthorizationEvidence> {
        self.authorization.as_ref()
    }
    #[must_use]
    pub fn trace(&self) -> Option<&TraceContext> {
        self.trace.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value_objects::Specialty;

    #[test]
    fn historical_record_without_authorization_keeps_its_exact_json() {
        let historical = r#"{"position":1,"event":{"kind":"council_deleted","fact":"research"}}"#;
        let record: CouncilJournalRecord = serde_json::from_str(historical).unwrap();

        assert!(record.authorization().is_none());
        assert!(record.trace().is_none());
        assert_eq!(serde_json::to_string(&record).unwrap(), historical);
        assert_eq!(
            record.event(),
            &CouncilJournalEvent::CouncilDeleted(Specialty::new("research").unwrap())
        );
    }

    #[test]
    fn a_traced_record_round_trips_its_trace() {
        let trace =
            TraceContext::parse("00-11111111111111111111111111111111-2222222222222222-01").unwrap();
        let record = CouncilJournalRecord::new(
            CouncilJournalPosition::FIRST,
            CouncilJournalEvent::CouncilDeleted(Specialty::new("research").unwrap()),
        )
        .with_trace(Some(trace.clone()));

        let json = serde_json::to_string(&record).unwrap();
        let decoded: CouncilJournalRecord = serde_json::from_str(&json).unwrap();

        assert_eq!(decoded.trace(), Some(&trace));
        assert_eq!(decoded, record);
    }
}
