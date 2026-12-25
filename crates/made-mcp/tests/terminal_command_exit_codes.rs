//! What a script reads from `grant` and `approve-guard`: `2` for a call
//! that was wrong before any store was opened, `1` for a store or a
//! policy that refused.

#![cfg(feature = "embedded")]

use std::path::Path;
use std::process::{Command, Stdio};

fn exit_code(store: &Path, command: &str, arguments: &[&str]) -> i32 {
    Command::new(env!("CARGO_BIN_EXE_made-mcp"))
        .arg(command)
        .arg(store)
        .args(arguments)
        .env("MADE_AUTH_POLICY_ID", "policy")
        .env("MADE_AUTH_TRUSTED_HOST_ID", "host")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run made-mcp")
        .code()
        .expect("made-mcp exits by itself")
}

#[test]
fn no_terminal_is_a_usage_error_and_a_missing_store_is_a_refusal() {
    let directory = tempfile::tempdir().unwrap();
    let store = directory.path().join("ceremonies.sqlite3");

    assert_eq!(exit_code(&store, "grant", &["--profile", "core"]), 2);
    let approve = ["--ceremony", "c", "--guard", "g", "--role", "R"];
    assert_eq!(exit_code(&store, "approve-guard", &approve), 2);
    assert_eq!(exit_code(&store, "grant", &["--show"]), 1);
    assert!(!store.exists());
}
