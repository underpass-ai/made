//! What a `made_get_help` call asks for.
//!
//! `audience` keeps returning the whole guide, as it always has, because
//! plugin skills and hosts already call it that way. `topic` returns one
//! card. Neither returns the topic index, so a host that knows nothing can
//! start from `made_get_help {}`. Both at once is refused: the two answers
//! are different documents and the caller has to pick one.

use serde_json::{Map, Value};

use super::help_topic::HelpTopic;
use super::HelpAudience;

pub(super) enum HelpRequest {
    Index,
    Audience(HelpAudience),
    Topic(HelpTopic),
}

impl HelpRequest {
    pub(super) fn parse(arguments: &Value) -> Result<Self, String> {
        let Value::Object(object) = arguments else {
            return Err("made_get_help arguments must be an object".to_owned());
        };
        reject_unknown_fields(object)?;
        let audience = object.get("audience");
        let topic = object.get("topic");
        match (audience, topic) {
            (Some(_), Some(_)) => Err(
                "made_get_help takes `audience` or `topic`, not both: `audience` is the whole guide, `topic` one card".to_owned(),
            ),
            (None, None) => Ok(Self::Index),
            (Some(audience), None) => match audience.as_str() {
                Some("user") => Ok(Self::Audience(HelpAudience::User)),
                Some("agent") => Ok(Self::Audience(HelpAudience::Agent)),
                Some(other) => Err(format!(
                    "made_get_help audience must be `user` or `agent`, got `{other}`"
                )),
                None => Err("made_get_help field `audience` must be a string".to_owned()),
            },
            (None, Some(topic)) => topic
                .as_str()
                .ok_or_else(|| "made_get_help field `topic` must be a string".to_owned())
                .and_then(HelpTopic::parse)
                .map(Self::Topic),
        }
    }
}

fn reject_unknown_fields(object: &Map<String, Value>) -> Result<(), String> {
    let unknown = object
        .keys()
        .filter(|key| !matches!(key.as_str(), "audience" | "topic"))
        .cloned()
        .collect::<Vec<_>>();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "made_get_help received unknown fields: {}",
            unknown.join(", ")
        ))
    }
}
