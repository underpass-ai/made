//! The topic index and one card per topic.
//!
//! Every card is projected from material the audience documents already
//! carry — the capability groups, the workflows, the declared limits, the
//! authority boundaries, the pattern catalog — and filtered by the same
//! rule: a topic the active backend does not serve is neither listed nor
//! answered. A card is short on purpose: it is what a host reads before a
//! tool's first use or after a refusal, not the whole manual again.

use std::fmt::Write as _;

use serde_json::{json, Value};

use super::capability_group::CAPABILITY_GROUPS;
use super::declared_limits::declared_limits;
use super::help_scope::HelpScope;
use super::help_topic::HelpTopic;
use super::workflow_catalog::workflow_tools;
use super::{agent_help, user_help, SCHEMA_VERSION};
use crate::protocol::{
    design_pattern_catalog, design_pattern_definition, ToolErrorCode, DESIGN_CEREMONY_TOOL,
    GET_HELP_TOOL,
};

/// Every topic the active backend can answer, one line each.
pub(super) fn topic_index(scope: &HelpScope<'_>) -> Value {
    let mut topics = Vec::new();
    if scope.names.contains(DESIGN_CEREMONY_TOOL) {
        topics.push(entry(
            &HelpTopic::Patterns,
            "Every shipped design pattern, one line each.",
        ));
        for pattern in design_pattern_catalog() {
            let id = pattern["id"].as_str().unwrap_or_default();
            let description = pattern["description"].as_str().unwrap_or_default();
            topics.push(entry(&HelpTopic::Pattern(id.to_owned()), description));
        }
    }
    for workflow in scope.workflows {
        let id = workflow["id"].as_str().unwrap_or_default();
        let title = workflow["title"].as_str().unwrap_or_default();
        topics.push(entry(&HelpTopic::Workflow(id.to_owned()), title));
    }
    for group in CAPABILITY_GROUPS {
        if group.tools.iter().any(|tool| scope.names.contains(*tool)) {
            topics.push(entry(&HelpTopic::group(group.id), group.description));
        }
    }
    topics.push(entry(
        &HelpTopic::Authority,
        "What a ceremony never authorizes, and what not to infer from it.",
    ));
    if !declared_limits(scope.names).is_empty() {
        topics.push(entry(&HelpTopic::Limits, "What this release does not do."));
    }
    topics.push(entry(
        &HelpTopic::Errors,
        "The five error codes and what each asks of the caller.",
    ));

    let mut markdown = format!(
        "# made help topics\n\nRead one with `{GET_HELP_TOOL} {{\"topic\":\"<topic>\"}}`; \
         `{{\"audience\":\"user\"}}` or `{{\"audience\":\"agent\"}}` returns the whole guide.\n"
    );
    for topic in &topics {
        let name = topic["topic"].as_str().unwrap_or_default();
        let summary = topic["summary"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n- `{name}` — {summary}");
    }
    markdown.push('\n');

    json!({
        "schema_version": SCHEMA_VERSION,
        "topic": "index",
        "summary": "Every help topic this server answers. Read the one card you need before a tool's first use or after a refusal.",
        "topics": topics,
        "help_markdown": markdown,
    })
}

/// One topic's card, or a refusal that names the index.
pub(super) fn topic_card(topic: &HelpTopic, scope: &HelpScope<'_>) -> Result<Value, String> {
    let unknown = || {
        format!("made_get_help has no topic `{topic}` on this server; call made_get_help {{}} for the list")
    };
    let mut card = match topic {
        HelpTopic::Patterns if scope.names.contains(DESIGN_CEREMONY_TOOL) => patterns_card(),
        HelpTopic::Pattern(id) if scope.names.contains(DESIGN_CEREMONY_TOOL) => {
            pattern_card(&design_pattern_definition(id).ok_or_else(unknown)?)
        }
        HelpTopic::Workflow(id) => scope
            .workflows
            .iter()
            .find(|workflow| workflow["id"] == id.as_str())
            .map(workflow_card)
            .ok_or_else(unknown)?,
        HelpTopic::Group(id) => group_card(id, scope).ok_or_else(unknown)?,
        HelpTopic::Authority => authority_card(scope),
        HelpTopic::Limits if !declared_limits(scope.names).is_empty() => limits_card(scope),
        HelpTopic::Errors => errors_card(scope),
        _ => return Err(unknown()),
    };
    let object = card.as_object_mut().expect("a card is an object");
    object.insert("schema_version".to_owned(), json!(SCHEMA_VERSION));
    object.insert("topic".to_owned(), json!(topic.to_string()));
    Ok(card)
}

fn entry(topic: &HelpTopic, summary: &str) -> Value {
    json!({ "topic": topic.to_string(), "summary": summary })
}

fn patterns_card() -> Value {
    let patterns = design_pattern_catalog();
    let mut markdown = format!(
        "# Design patterns\n\n`roundtable_fixed_order` is a ceremony preset: pass it as `pattern` to `{DESIGN_CEREMONY_TOOL}`. \
         The stage patterns are YAML fragments to adapt into `stages`.\n"
    );
    for pattern in &patterns {
        let id = pattern["id"].as_str().unwrap_or_default();
        let scope = pattern["scope"].as_str().unwrap_or_default();
        let description = pattern["description"].as_str().unwrap_or_default();
        let _ = write!(
            markdown,
            "\n- `{id}` ({scope}) — {description} Topic: `pattern:{id}`."
        );
    }
    markdown.push('\n');
    json!({
        "summary": "The shipped design patterns. Read one pattern's topic for its YAML fragment.",
        "patterns": patterns,
        "help_markdown": markdown,
    })
}

fn pattern_card(pattern: &Value) -> Value {
    let id = pattern["id"].as_str().unwrap_or_default();
    let scope = pattern["scope"].as_str().unwrap_or_default();
    let description = pattern["description"].as_str().unwrap_or_default();
    let usage = if scope == "ceremony" {
        format!(
            "Pass `\"pattern\":\"{id}\"` to `{DESIGN_CEREMONY_TOOL}` with `stages` empty or absent. \
             The fragment is the canonical three-seat example; the preset substitutes your participants."
        )
    } else {
        format!(
            "The fragment is a complete, executable example of this stage pattern: adapt it into \
             your own design. It is not a value of `pattern` in `{DESIGN_CEREMONY_TOOL}`."
        )
    };
    // The YAML travels once, in `definition_fragment_yaml`, not again in
    // the Markdown: the card is read on demand, but still read whole.
    let markdown = format!(
        "# Pattern `{id}` ({scope})\n\n{description}\n\n{usage}\n\nThe YAML is in `definition_fragment_yaml`.\n"
    );
    json!({
        "summary": description,
        "id": id,
        "scope": scope,
        "definition_fragment_yaml": pattern["definition_fragment_yaml"],
        "usage": usage,
        "help_markdown": markdown,
    })
}

fn workflow_card(workflow: &Value) -> Value {
    let title = workflow["title"].as_str().unwrap_or_default();
    let summary = workflow["summary"].as_str().unwrap_or_default();
    let mut markdown = format!("# {title}\n\n{summary}\n");
    for step in workflow["steps"].as_array().into_iter().flatten() {
        let order = step["order"].as_u64().unwrap_or_default();
        let tool = step["tool"].as_str().unwrap_or_default();
        let purpose = step["purpose"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n{order}. `{tool}` — {purpose}");
    }
    markdown.push('\n');
    json!({
        "summary": summary,
        "workflow": workflow,
        "help_markdown": markdown,
    })
}

fn group_card(id: &str, scope: &HelpScope<'_>) -> Option<Value> {
    let group = CAPABILITY_GROUPS.iter().find(|group| group.id == id)?;
    let tools = scope
        .catalog
        .iter()
        .filter(|tool| {
            tool["name"]
                .as_str()
                .is_some_and(|name| group.tools.contains(&name))
        })
        .map(|tool| json!({ "name": tool["name"], "description": tool["description"] }))
        .collect::<Vec<_>>();
    if tools.is_empty() {
        return None;
    }
    // The routes and the limits come inline: the card is read after a
    // refusal, and a second call to find the sequence is one too many.
    let workflows = scope
        .workflows
        .iter()
        .filter(|workflow| workflow_tools(workflow).any(|tool| group.tools.contains(&tool)))
        .cloned()
        .collect::<Vec<_>>();
    let limits = declared_limits(scope.names)
        .into_iter()
        .filter(|limit| limit["capability"] == id)
        .collect::<Vec<_>>();

    let mut markdown = format!("# Capability group `{id}`\n\n{}\n", group.description);
    for tool in &tools {
        let name = tool["name"].as_str().unwrap_or_default();
        let description = tool["description"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n- `{name}` — {description}");
    }
    markdown.push('\n');
    for workflow in &workflows {
        let title = workflow["title"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n## Route: {title}\n");
        for step in workflow["steps"].as_array().into_iter().flatten() {
            let order = step["order"].as_u64().unwrap_or_default();
            let tool = step["tool"].as_str().unwrap_or_default();
            let purpose = step["purpose"].as_str().unwrap_or_default();
            let _ = write!(markdown, "\n{order}. `{tool}` — {purpose}");
        }
        markdown.push('\n');
    }
    if !limits.is_empty() {
        markdown.push_str("\n## Limits\n");
        for limit in &limits {
            let statement = limit["limit"].as_str().unwrap_or_default();
            let instead = limit["instead"].as_str().unwrap_or_default();
            let _ = write!(markdown, "\n- {statement} Instead: {instead}");
        }
        markdown.push('\n');
    }
    Some(json!({
        "summary": group.description,
        "tools": tools,
        "workflows": workflows,
        "declared_limits": limits,
        "help_markdown": markdown,
    }))
}

fn authority_card(scope: &HelpScope<'_>) -> Value {
    let user = user_help(scope.workflows, scope.names);
    let agent = agent_help(scope.workflows, scope.names);
    let authority = user["authority"].as_str().unwrap_or_default();
    let boundaries = agent["authority_boundaries"].clone();
    let mut markdown = format!("# Authority\n\n{authority}\n");
    for boundary in boundaries.as_array().into_iter().flatten() {
        let rule = boundary["rule"].as_str().unwrap_or_default();
        let forbidden = boundary["forbidden_inference"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n- {rule} Do not infer: {forbidden}");
    }
    markdown.push('\n');
    json!({
        "summary": authority,
        "authority_boundaries": boundaries,
        "help_markdown": markdown,
    })
}

fn limits_card(scope: &HelpScope<'_>) -> Value {
    let limits = declared_limits(scope.names);
    let mut markdown = String::from("# Declared limits\n");
    for limit in &limits {
        let capability = limit["capability"].as_str().unwrap_or_default();
        let statement = limit["limit"].as_str().unwrap_or_default();
        let instead = limit["instead"].as_str().unwrap_or_default();
        let _ = write!(
            markdown,
            "\n- **{capability}:** {statement} Instead: {instead}"
        );
    }
    markdown.push('\n');
    json!({
        "summary": "What this release does not do, and what to do instead.",
        "declared_limits": limits,
        "help_markdown": markdown,
    })
}

fn errors_card(scope: &HelpScope<'_>) -> Value {
    let codes = [
        (ToolErrorCode::InvalidRequest, "The arguments do not fit the tool's schema. Fix them; the engine was not reached."),
        (ToolErrorCode::Refused, "The engine looked at the call and said no. Repeating it unchanged earns the same answer."),
        (ToolErrorCode::NotFound, "What the call named is not there. Ask for something else."),
        (ToolErrorCode::Conflict, "Somebody else wrote first. Read the session again and call once more."),
        (ToolErrorCode::Unavailable, "The engine could not be reached. Wait, then retry."),
    ]
    .into_iter()
    .map(|(code, remedy)| {
        json!({ "code": code.as_str(), "retryable": code.is_retryable(), "remedy": remedy })
    })
    .collect::<Vec<_>>();
    let handling = agent_help(scope.workflows, scope.names)["error_handling"].clone();

    let mut markdown = String::from(
        "# Errors\n\nA failed tool call has `isError: true` and `{code, message, retryable}`. \
         A refusal or an invalid request ends with a `Help:` line naming the topic to read.\n",
    );
    for code in &codes {
        let name = code["code"].as_str().unwrap_or_default();
        let remedy = code["remedy"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n- `{name}` — {remedy}");
    }
    markdown.push('\n');
    for error in handling.as_array().into_iter().flatten() {
        let signal = error["signal"].as_str().unwrap_or_default();
        let response = error["response"].as_str().unwrap_or_default();
        let _ = write!(markdown, "\n- **{signal}:** {response}");
    }
    markdown.push('\n');
    json!({
        "summary": "The five error codes, whether each is worth retrying, and how to handle a failed call.",
        "codes": codes,
        "error_handling": handling,
        "help_markdown": markdown,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{catalog_names, workflow_catalog::available_workflows};
    use super::*;
    use crate::protocol::{available_tool_catalog, is_server_tool};

    fn with_scope<T>(supports: impl Fn(&str) -> bool, read: impl FnOnce(&HelpScope<'_>) -> T) -> T {
        let catalog = available_tool_catalog(supports);
        let names = catalog_names(&catalog);
        let workflows = available_workflows(&names);
        read(&HelpScope {
            catalog: &catalog,
            names: &names,
            workflows: &workflows,
        })
    }

    #[test]
    fn every_listed_topic_answers_with_its_own_card() {
        for supports in [(|_: &str| true) as fn(&str) -> bool, is_server_tool] {
            with_scope(supports, |scope| {
                let index = topic_index(scope);
                let topics = index["topics"].as_array().unwrap();
                assert!(!topics.is_empty());
                for entry in topics {
                    let spelling = entry["topic"].as_str().unwrap();
                    let topic = HelpTopic::parse(spelling).unwrap();
                    let card = topic_card(&topic, scope)
                        .unwrap_or_else(|error| panic!("{spelling}: {error}"));
                    assert_eq!(card["topic"], spelling);
                    assert!(card["help_markdown"]
                        .as_str()
                        .is_some_and(|md| !md.is_empty()));
                    assert!(
                        card["summary"].as_str().is_some_and(|s| !s.is_empty()),
                        "{spelling}"
                    );
                }
            });
        }
    }

    #[test]
    fn a_pattern_card_carries_the_yaml_the_schema_no_longer_does() {
        with_scope(
            |_| true,
            |scope| {
                let card = topic_card(&HelpTopic::Pattern("advisor".to_owned()), scope).unwrap();
                let yaml = card["definition_fragment_yaml"].as_str().unwrap();
                assert!(yaml.contains("name: advisor"), "{yaml}");
                // Once, not twice: the Markdown points at the field.
                assert!(!card["help_markdown"].as_str().unwrap().contains(yaml));
                assert!(card["usage"]
                    .as_str()
                    .unwrap()
                    .contains("not a value of `pattern`"));

                let preset = topic_card(
                    &HelpTopic::Pattern("roundtable_fixed_order".to_owned()),
                    scope,
                )
                .unwrap();
                assert!(preset["usage"]
                    .as_str()
                    .unwrap()
                    .contains(r#""pattern":"roundtable_fixed_order""#));
            },
        );
    }

    #[test]
    fn a_topic_this_backend_does_not_serve_is_refused_with_the_index() {
        // Only the two server-owned tools: no design, no execution.
        with_scope(is_server_tool, |scope| {
            let index = topic_index(scope).to_string();
            assert!(!index.contains("pattern:"), "{index}");
            for topic in [
                HelpTopic::Patterns,
                HelpTopic::Pattern("advisor".to_owned()),
                HelpTopic::group("ceremony_execution"),
                HelpTopic::Workflow("design_review_and_publish".to_owned()),
            ] {
                let error = topic_card(&topic, scope).unwrap_err();
                assert!(error.contains("made_get_help {}"), "{error}");
            }
        });
        with_scope(
            |_| true,
            |scope| {
                let error = topic_card(&HelpTopic::Pattern("no_such_pattern".to_owned()), scope)
                    .unwrap_err();
                assert!(error.contains("pattern:no_such_pattern"), "{error}");
            },
        );
    }

    #[test]
    fn a_group_card_lists_its_tools_and_the_routes_that_use_them() {
        with_scope(
            |_| true,
            |scope| {
                let card = topic_card(&HelpTopic::group("ceremony_design"), scope).unwrap();
                let tools = card["tools"].as_array().unwrap();
                assert!(tools
                    .iter()
                    .any(|tool| tool["name"] == DESIGN_CEREMONY_TOOL));
                assert!(card["workflows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|workflow| workflow["id"] == "design_review_and_publish"));
                assert!(card["help_markdown"]
                    .as_str()
                    .unwrap()
                    .contains("## Route: Design and review a ceremony"));
            },
        );
    }

    #[test]
    fn the_errors_card_agrees_with_the_codes_on_retrying() {
        with_scope(
            |_| true,
            |scope| {
                let card = topic_card(&HelpTopic::Errors, scope).unwrap();
                for code in card["codes"].as_array().unwrap() {
                    let retryable =
                        matches!(code["code"].as_str(), Some("unavailable" | "conflict"));
                    assert_eq!(code["retryable"], retryable, "{code}");
                }
            },
        );
    }
}
