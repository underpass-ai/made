//! What the active backend serves, as every help card reads it.
//!
//! One value rather than three arguments threaded through every card: a
//! card answers only about tools, routes and groups this server serves,
//! and all three come from the same filtered catalog.

use std::collections::BTreeSet;

use serde_json::Value;

pub(super) struct HelpScope<'a> {
    pub(super) catalog: &'a [Value],
    pub(super) names: &'a BTreeSet<String>,
    pub(super) workflows: &'a [Value],
}
