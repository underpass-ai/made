//! One topic of `made_get_help`, as a host names it.
//!
//! The two audience documents answer everything at once; a topic answers
//! one thing, so a host reads the card it needs instead of the whole
//! manual. The spelling is a prefix and an id (`pattern:advisor`,
//! `workflow:design_review_and_publish`, `group:ceremony_execution`) or a
//! bare word, so the index can list every topic the active backend serves
//! and an error can name the one card that explains it.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HelpTopic {
    /// Every shipped design pattern, one line each.
    Patterns,
    /// One shipped design pattern with its YAML fragment.
    Pattern(String),
    /// One ordered route through the tools.
    Workflow(String),
    /// One capability group and the tools in it.
    Group(String),
    /// What a ceremony never authorizes, and what not to infer.
    Authority,
    /// What this release does not do.
    Limits,
    /// The five error codes and what each asks of the caller.
    Errors,
}

const PATTERN_PREFIX: &str = "pattern:";
const WORKFLOW_PREFIX: &str = "workflow:";
const GROUP_PREFIX: &str = "group:";

impl HelpTopic {
    /// Read a topic as a host spelled it. Whether the id exists in the
    /// active backend is the card's question, not the parser's.
    pub(crate) fn parse(spelling: &str) -> Result<Self, String> {
        let id = |prefix: &str| {
            spelling
                .strip_prefix(prefix)
                .filter(|id| !id.trim().is_empty())
                .map(str::to_owned)
        };
        match spelling {
            "patterns" => return Ok(Self::Patterns),
            "authority" => return Ok(Self::Authority),
            "limits" => return Ok(Self::Limits),
            "errors" => return Ok(Self::Errors),
            _ => {}
        }
        if let Some(id) = id(PATTERN_PREFIX) {
            return Ok(Self::Pattern(id));
        }
        if let Some(id) = id(WORKFLOW_PREFIX) {
            return Ok(Self::Workflow(id));
        }
        if let Some(id) = id(GROUP_PREFIX) {
            return Ok(Self::Group(id));
        }
        Err(format!(
            "made_get_help has no topic `{spelling}`; call made_get_help {{}} for the list"
        ))
    }

    pub(crate) fn group(id: &str) -> Self {
        Self::Group(id.to_owned())
    }
}

impl fmt::Display for HelpTopic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Patterns => formatter.write_str("patterns"),
            Self::Pattern(id) => write!(formatter, "{PATTERN_PREFIX}{id}"),
            Self::Workflow(id) => write!(formatter, "{WORKFLOW_PREFIX}{id}"),
            Self::Group(id) => write!(formatter, "{GROUP_PREFIX}{id}"),
            Self::Authority => formatter.write_str("authority"),
            Self::Limits => formatter.write_str("limits"),
            Self::Errors => formatter.write_str("errors"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_reads_back_as_it_was_spelled() {
        for spelling in [
            "patterns",
            "pattern:advisor",
            "workflow:design_review_and_publish",
            "group:ceremony_execution",
            "authority",
            "limits",
            "errors",
        ] {
            assert_eq!(HelpTopic::parse(spelling).unwrap().to_string(), spelling);
        }
    }

    #[test]
    fn an_unknown_word_or_an_empty_id_points_to_the_index() {
        for spelling in ["", "pattern:", "group: ", "everything", "Pattern:advisor"] {
            let error = HelpTopic::parse(spelling).unwrap_err();
            assert!(error.contains("made_get_help {}"), "{error}");
        }
    }
}
