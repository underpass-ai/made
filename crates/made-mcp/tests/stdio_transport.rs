//! The stdio loop itself, below any tool: what a line has to be, and
//! what one bad line may cost.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

/// Feed raw bytes to a fixture server until stdin closes; return its
/// responses.
fn responses_to(input: &[u8]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_made-mcp"))
        .env("MADE_MCP_BACKEND", "fixture")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start made-mcp");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input)
        .expect("write to made-mcp");
    let output = child.wait_with_output().expect("made-mcp exits");
    assert!(output.status.success(), "{:?}", output.status);
    String::from_utf8(output.stdout)
        .expect("responses are UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON-RPC response per line"))
        .collect()
}

#[test]
fn a_line_that_is_not_utf8_is_refused_and_the_server_keeps_serving() {
    let mut input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"x\":\"\xff\"}\n".to_vec();
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n");

    let responses = responses_to(&input);

    assert_eq!(responses.len(), 2, "{responses:?}");
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], -32700);
    assert_eq!(
        responses[1],
        json!({"jsonrpc": "2.0", "id": 2, "result": {}})
    );
}

#[test]
fn blank_and_crlf_lines_and_a_missing_final_newline_are_accepted() {
    let responses = responses_to(
        b"\r\n  \n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\r\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}",
    );

    let ids = responses
        .iter()
        .map(|r| r["id"].clone())
        .collect::<Vec<_>>();
    assert_eq!(ids, [json!(1), json!(2)]);
}
