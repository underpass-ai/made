//! [`ExportFailureWarning`] — decides when a failed OTLP export is worth a
//! log line.
//!
//! A collector outage fails every batch, one every few seconds. Logging
//! each would drown the log, logging none hides the outage; the first
//! failure warns at once and later ones are folded into one warning per
//! interval that says how much was lost since the previous one.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Failures folded into one warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FailureTally {
    pub(super) failed_exports: u64,
    pub(super) dropped_spans: u64,
}

/// Rate limiter for export-failure warnings.
#[derive(Debug)]
pub(super) struct ExportFailureWarning {
    interval: Duration,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    last_warned: Option<Instant>,
    pending: Option<FailureTally>,
}

impl ExportFailureWarning {
    pub(super) fn new(interval: Duration) -> Self {
        Self {
            interval,
            state: Mutex::new(State::default()),
        }
    }

    /// Record one failed export of `spans` spans at `now`. Returns the
    /// tally to report when a warning is due, `None` while it is folded
    /// into the next one.
    pub(super) fn record(&self, spans: usize, now: Instant) -> Option<FailureTally> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tally = state.pending.get_or_insert(FailureTally {
            failed_exports: 0,
            dropped_spans: 0,
        });
        tally.failed_exports += 1;
        tally.dropped_spans += u64::try_from(spans).unwrap_or(u64::MAX);
        let due = state
            .last_warned
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval);
        if !due {
            return None;
        }
        state.last_warned = Some(now);
        state.pending.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_mins(1);

    #[test]
    fn the_first_failure_warns_at_once() {
        let warning = ExportFailureWarning::new(INTERVAL);
        assert_eq!(
            warning.record(3, Instant::now()),
            Some(FailureTally {
                failed_exports: 1,
                dropped_spans: 3
            })
        );
    }

    #[test]
    fn failures_inside_the_interval_are_folded_into_the_next_warning() {
        let warning = ExportFailureWarning::new(INTERVAL);
        let start = Instant::now();
        assert!(warning.record(1, start).is_some());
        assert_eq!(warning.record(2, start + Duration::from_secs(5)), None);
        assert_eq!(warning.record(4, start + Duration::from_secs(10)), None);
        assert_eq!(
            warning.record(8, start + INTERVAL),
            Some(FailureTally {
                failed_exports: 3,
                dropped_spans: 14
            })
        );
    }

    #[test]
    fn a_warning_resets_the_tally() {
        let warning = ExportFailureWarning::new(INTERVAL);
        let start = Instant::now();
        warning.record(5, start);
        assert_eq!(
            warning.record(1, start + INTERVAL),
            Some(FailureTally {
                failed_exports: 1,
                dropped_spans: 1
            })
        );
    }
}
