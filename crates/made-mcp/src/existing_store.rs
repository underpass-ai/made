use std::path::Path;

/// Refuse a path that holds no store, before anything opens it.
///
/// Opening creates what is missing. That is right for the server and
/// for bootstrap; for a command that reads or decides over a store that
/// must already be there, it turns a mistyped path into an empty store
/// and an answer about the wrong one.
pub(crate) fn require_existing_store(store: &Path) -> Result<(), String> {
    if store.exists() {
        return Ok(());
    }
    Err(format!(
        "no store at `{}`; bootstrap it first (the plugin's made-setup does)",
        store.display()
    ))
}
