//! The `Help:` line a refused or invalid call ends with.
//!
//! A refusal says what went wrong; the line says which card explains the
//! tool, so a host reads that one card instead of the whole guide or
//! guessing. The tool's capability group is the card: it lists the
//! group's tools and the routes that use them. One mapping, here, rather
//! than a pointer written at every call site.

use super::capability_group::CAPABILITY_GROUPS;
use super::help_topic::HelpTopic;
use crate::protocol::{ToolErrorCode, GET_HELP_TOOL};

/// The line to append to a failed call's text, or `None` when reading a
/// card would not help: waiting fixes `unavailable`, reading again fixes
/// `conflict`, `not_found` names what is missing, and a tool this server
/// does not serve (hidden by the profile, or unknown) has no card here —
/// its refusal already names the remedy.
///
/// A served tool's group always has a card, because the card lists the
/// group's served tools and this one is among them.
pub(crate) fn help_line(
    tool: &str,
    code: ToolErrorCode,
    serves: impl Fn(&str) -> bool,
) -> Option<String> {
    if !matches!(code, ToolErrorCode::Refused | ToolErrorCode::InvalidRequest) {
        return None;
    }
    if tool == GET_HELP_TOOL {
        return Some(format!("Help: {GET_HELP_TOOL} {{}}"));
    }
    if !serves(tool) {
        return None;
    }
    let group = CAPABILITY_GROUPS
        .iter()
        .find(|group| group.tools.contains(&tool))?;
    Some(format!(
        "Help: {GET_HELP_TOOL} {{\"topic\":\"{}\"}}",
        HelpTopic::group(group.id)
    ))
}

#[cfg(test)]
mod tests {
    use super::super::help_result;
    use super::*;
    use crate::protocol::{available_tool_catalog, CLAIM_CEREMONY_STEP_TOOL, DESIGN_CEREMONY_TOOL};
    use crate::tool_profile::ToolProfile;

    fn all(_: &str) -> bool {
        true
    }

    /// Every pointer a server can print answers on that server: under
    /// the full catalog and under the core profile, for every tool.
    #[test]
    fn every_help_line_names_a_topic_its_server_answers() {
        for profile in [ToolProfile::full(), ToolProfile::core()] {
            let serves = |tool: &str| profile.admits(tool);
            for tool in available_tool_catalog(all) {
                let name = tool["name"].as_str().unwrap();
                let Some(line) = help_line(name, ToolErrorCode::Refused, serves) else {
                    assert!(!serves(name), "{name} is served but has no Help line");
                    continue;
                };
                let arguments: serde_json::Value =
                    serde_json::from_str(line.strip_prefix("Help: made_get_help ").unwrap())
                        .unwrap();
                help_result(&arguments, serves).unwrap_or_else(|error| {
                    panic!(
                        "{} {name}: `{line}` does not answer: {error}",
                        profile.name()
                    )
                });
            }
        }
    }

    #[test]
    fn a_tool_the_profile_hides_gets_no_line() {
        let core = ToolProfile::core();
        let hidden = available_tool_catalog(all)
            .into_iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .find(|name| !core.admits(name))
            .expect("core hides at least one tool");
        assert_eq!(
            help_line(&hidden, ToolErrorCode::InvalidRequest, |tool| core
                .admits(tool)),
            None
        );
    }

    #[test]
    fn a_refusal_names_the_card_of_the_tool_it_refused() {
        assert_eq!(
            help_line(DESIGN_CEREMONY_TOOL, ToolErrorCode::InvalidRequest, all).as_deref(),
            Some(r#"Help: made_get_help {"topic":"group:ceremony_design"}"#)
        );
        assert!(
            help_line(CLAIM_CEREMONY_STEP_TOOL, ToolErrorCode::Refused, all)
                .is_some_and(|line| line.starts_with(r#"Help: made_get_help {"topic":"group:"#))
        );
    }

    #[test]
    fn a_failure_reading_cannot_fix_gets_no_line() {
        for code in [
            ToolErrorCode::Unavailable,
            ToolErrorCode::Conflict,
            ToolErrorCode::NotFound,
        ] {
            assert_eq!(help_line(DESIGN_CEREMONY_TOOL, code, all), None);
        }
    }

    #[test]
    fn a_bad_help_call_points_to_the_index_and_an_unknown_tool_to_nothing() {
        assert_eq!(
            help_line(GET_HELP_TOOL, ToolErrorCode::InvalidRequest, all).as_deref(),
            Some("Help: made_get_help {}")
        );
        assert_eq!(
            help_line("made_no_such_tool", ToolErrorCode::Refused, all),
            None
        );
    }
}
