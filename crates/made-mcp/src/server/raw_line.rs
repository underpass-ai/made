use serde_json::Value;

use super::{jsonrpc_error, MadeMcpServer};

impl MadeMcpServer {
    /// Handle one raw line as it arrived on the transport.
    ///
    /// A blank line asks for nothing. A line that is not UTF-8 is not
    /// JSON either: it gets a parse error of its own and says nothing
    /// about the lines after it. It is refused rather than repaired,
    /// because a repaired request is not the one the host sent.
    pub async fn handle_line_bytes(&self, line: &[u8]) -> Option<String> {
        match std::str::from_utf8(line) {
            Ok(line) if line.trim().is_empty() => None,
            Ok(line) => self.handle_json_line(line).await,
            Err(error) => Some(jsonrpc_error(
                Value::Null,
                -32700,
                &format!("invalid JSON-RPC message: {error}"),
            )),
        }
    }
}
