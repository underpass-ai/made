//! [`FailureTally`] — the failed exports folded into one warning.

/// Failed export calls and the spans they carried, since the previous
/// warning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FailureTally {
    pub(super) failed_exports: u64,
    pub(super) dropped_spans: u64,
}

impl FailureTally {
    /// Fold one failed export of `spans` spans into the tally.
    pub(super) fn add(&mut self, spans: usize) {
        self.failed_exports += 1;
        self.dropped_spans += u64::try_from(spans).unwrap_or(u64::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_adds_one_call_and_its_spans() {
        let mut tally = FailureTally::default();
        tally.add(3);
        tally.add(0);
        assert_eq!(
            tally,
            FailureTally {
                failed_exports: 2,
                dropped_spans: 3
            }
        );
    }
}
