//! [`ExportFailureWarning`] — decides when a failed OTLP export is worth a
//! log line.
//!
//! A collector outage fails every batch, one every few seconds. Logging
//! each would drown the log, logging none hides the outage; the first
//! failure warns at once and later ones are folded into one warning per
//! interval that says how much was lost since the previous one.

use std::time::{Duration, Instant};

use super::failure_tally::FailureTally;

/// Rate limiter for export-failure warnings. The exporter shares it
/// behind a mutex.
#[derive(Debug)]
pub(super) struct ExportFailureWarning {
    interval: Duration,
    last_warned: Option<Instant>,
    pending: FailureTally,
}

impl ExportFailureWarning {
    pub(super) fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_warned: None,
            pending: FailureTally::default(),
        }
    }

    /// Record one failed export of `spans` spans at `now`. Returns the
    /// tally to report when a warning is due, `None` while it is folded
    /// into the next one.
    pub(super) fn record(&mut self, spans: usize, now: Instant) -> Option<FailureTally> {
        self.pending.add(spans);
        let due = self
            .last_warned
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval);
        if !due {
            return None;
        }
        self.last_warned = Some(now);
        Some(std::mem::take(&mut self.pending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_mins(1);

    #[test]
    fn the_first_failure_warns_at_once() {
        let mut warning = ExportFailureWarning::new(INTERVAL);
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
        let mut warning = ExportFailureWarning::new(INTERVAL);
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
        let mut warning = ExportFailureWarning::new(INTERVAL);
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
