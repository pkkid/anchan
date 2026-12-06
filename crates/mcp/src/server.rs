//! The JSON-RPC side: framing, version handling and method dispatch.
//!
//! Stdio framing: one JSON-RPC message per line, UTF-8, in and out. The server writes only
//! responses to `output` (it sends no requests or notifications) and logs to `log`.

use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use anchan_core::{Error, app};
use anchan_engine::Session;
use serde_json::{Map, Value, json};

use crate::names::{Tool, ToolTable};
use crate::tools;

/// The current revision: stateless, with version and capabilities in each request's `_meta`.
pub const MODERN_VERSIONS: &[&str] = &["2026-07-28"];

/// Revisions negotiated with the `initialize` handshake, newest first. 2025-03-26 is left
/// out: it requires JSON-RPC batches, which the server does not accept.
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18"];

/// The longest input line read. A longer line is skipped and answered with `-32600`.
pub const MAX_LINE: usize = 16 * 1024 * 1024;

/// `_meta` key for the protocol version on each modern request.
pub const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
/// `_meta` key for the client capabilities on each modern request.
pub const META_CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
/// `_meta` key for the server identity on each modern result.
pub const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// JSON-RPC: the line is not JSON.
pub const PARSE_ERROR: i64 = -32700;
/// JSON-RPC: not a valid request object (also batches, which MCP does not use).
pub const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC: no such method.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC: bad params, including an unknown tool name.
pub const INVALID_PARAMS: i64 = -32602;
/// JSON-RPC: the server failed.
pub const INTERNAL_ERROR: i64 = -32603;
/// MCP: the request's protocol version is not one the server speaks.
pub const UNSUPPORTED_VERSION: i64 = -32022;

const INSTRUCTIONS: &str = "Anchan's tools are its commands: each command id is a tool with \
`.` as `_` (palette.add is palette_add). Every result is the envelope {ok, result} or \
{ok, error: {code, message}}. Destructive tools need \"confirm\": true. command_list lists \
every command with its params schema; command_batch runs several in order.";

/// A JSON-RPC error.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    /// The error code.
    pub code: i64,
    /// A short description.
    pub message: String,
    /// Extra data, if any.
    pub data: Option<Value>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> RpcError {
        RpcError {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// One MCP server over one session. The session lives as long as the server, so commands
/// see each other's state, as in an `anchan run` script.
pub struct Server {
    session: Session,
    tools: ToolTable,
}

impl Server {
    /// A server over this session's registry. Fails with `internal` when two commands would
    /// share a tool name.
    pub fn new(session: Session) -> Result<Server, Error> {
        let tools = ToolTable::new(session.registry())?;
        Ok(Server { session, tools })
    }

    /// The tool names.
    pub fn tools(&self) -> &ToolTable {
        &self.tools
    }

    /// Whether a command asked the app to quit; [`Server::serve`] stops after that response.
    pub fn quit_requested(&self) -> bool {
        self.session.quit_requested()
    }

    /// Reads messages from `input` until it ends or a command asks to quit, and writes one
    /// response line per request to `output`. Logs go to `log`. Fails only when reading
    /// `input` or writing `output` fails.
    pub fn serve(
        &mut self,
        input: &mut dyn BufRead,
        output: &mut dyn Write,
        log: &mut dyn Write,
    ) -> io::Result<()> {
        let mut line = Vec::new();
        loop {
            let read = read_line(input, &mut line, MAX_LINE)?;
            let response = match read {
                Line::End => return Ok(()),
                Line::TooLong => {
                    let _ = writeln!(log, "anchan mcp: skipped a line over {MAX_LINE} bytes");
                    Some(error_response(
                        Value::Null,
                        RpcError::new(INVALID_REQUEST, "message too large"),
                    ))
                }
                Line::Read => self.handle_line(&line, log),
            };
            if let Some(response) = response {
                write_message(output, &response)?;
            }
            if self.quit_requested() {
                let _ = writeln!(log, "anchan mcp: app.quit ran, stopping");
                return Ok(());
            }
        }
    }

    /// Handles one input line and returns the response, or `None` for notifications, blank
    /// lines and anything else that gets no answer. Never panics.
    pub fn handle_line(&mut self, line: &[u8], log: &mut dyn Write) -> Option<Value> {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim(),
            Err(_) => {
                let _ = writeln!(log, "anchan mcp: a line was not UTF-8");
                return Some(error_response(
                    Value::Null,
                    RpcError::new(PARSE_ERROR, "not valid UTF-8"),
                ));
            }
        };
        if text.is_empty() {
            return None;
        }
        let message: Value = match serde_json::from_str(text) {
            Ok(message) => message,
            Err(e) => {
                let _ = writeln!(log, "anchan mcp: a line was not JSON: {e}");
                return Some(error_response(
                    Value::Null,
                    RpcError::new(PARSE_ERROR, format!("not valid JSON: {e}")),
                ));
            }
        };
        match catch_unwind(AssertUnwindSafe(|| self.handle_message(message, log))) {
            Ok(response) => response,
            Err(_) => Some(error_response(
                Value::Null,
                RpcError::new(INTERNAL_ERROR, "the server failed on this message"),
            )),
        }
    }

    /// Handles one parsed message.
    pub fn handle_message(&mut self, message: Value, log: &mut dyn Write) -> Option<Value> {
        let Value::Object(mut message) = message else {
            let reason = if message.is_array() {
                "batches are not supported; send one message per line"
            } else {
                "a message must be a JSON object"
            };
            return Some(error_response(
                Value::Null,
                RpcError::new(INVALID_REQUEST, reason),
            ));
        };
        let id = match message.remove("id") {
            None => None,
            Some(id @ (Value::String(_) | Value::Number(_))) => Some(id),
            Some(_) => {
                return Some(error_response(
                    Value::Null,
                    RpcError::new(INVALID_REQUEST, "`id` must be a string or a number"),
                ));
            }
        };
        let method = match message.remove("method") {
            Some(Value::String(method)) => method,
            other => {
                // A response from the client (we send no requests) or junk.
                if id.is_none() || message.contains_key("result") || message.contains_key("error") {
                    let _ = writeln!(log, "anchan mcp: ignored a message without a method");
                    return None;
                }
                let reason = match other {
                    None => "missing `method`",
                    Some(_) => "`method` must be a string",
                };
                return Some(error_response(
                    id.unwrap_or(Value::Null),
                    RpcError::new(INVALID_REQUEST, reason),
                ));
            }
        };
        if message.get("jsonrpc") != Some(&Value::from("2.0")) {
            return id.map(|id| {
                error_response(
                    id,
                    RpcError::new(INVALID_REQUEST, "`jsonrpc` must be \"2.0\""),
                )
            });
        }
        let params = message.remove("params").unwrap_or(Value::Null);
        let Some(id) = id else {
            // Notifications (initialized, cancelled, ...) need no answer and change nothing.
            return None;
        };
        let response = match self.handle_request(&method, params) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => error_response(id, error),
        };
        Some(response)
    }

    /// Runs one request's method and returns its `result`.
    fn handle_request(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let params = match params {
            Value::Null => Map::new(),
            Value::Object(map) => map,
            _ => return Err(RpcError::new(INVALID_PARAMS, "`params` must be an object")),
        };
        let modern = check_modern(&params)?;
        let mut result = match method {
            "initialize" => initialize(&params)?,
            "server/discover" => discover(),
            "ping" => json!({}),
            "tools/list" => self.list_tools(&params)?,
            "tools/call" => self.call_tool(params)?,
            _ => {
                return Err(RpcError::new(
                    METHOD_NOT_FOUND,
                    format!("method not found: {method}"),
                ));
            }
        };
        if modern && let Value::Object(map) = &mut result {
            map.insert("resultType".to_owned(), Value::from("complete"));
            map.insert(
                "_meta".to_owned(),
                json!({ META_SERVER_INFO: server_info() }),
            );
        }
        Ok(result)
    }

    fn list_tools(&self, params: &Map<String, Value>) -> Result<Value, RpcError> {
        // Every tool fits on one page, so no cursor is ever handed out.
        if let Some(cursor) = params.get("cursor")
            && !cursor.is_null()
        {
            return Err(RpcError::new(INVALID_PARAMS, "unknown cursor"));
        }
        let list: Vec<Value> = self
            .tools
            .iter()
            .map(|(name, tool)| match tool {
                Tool::Helper(helper) => tools::helper_tool(helper),
                Tool::Command(spec) => tools::command_tool(name, spec),
            })
            .collect();
        Ok(json!({ "tools": list }))
    }

    fn call_tool(&mut self, mut params: Map<String, Value>) -> Result<Value, RpcError> {
        let name = match params.remove("name") {
            Some(Value::String(name)) => name,
            Some(_) => return Err(RpcError::new(INVALID_PARAMS, "`name` must be a string")),
            None => return Err(RpcError::new(INVALID_PARAMS, "missing `name`")),
        };
        let args = match params.remove("arguments") {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(args @ Value::Object(_)) => args,
            Some(_) => {
                return Err(RpcError::new(
                    INVALID_PARAMS,
                    "`arguments` must be an object",
                ));
            }
        };
        let Some(tool) = self.tools.get(&name) else {
            return Err(RpcError::new(
                INVALID_PARAMS,
                format!("Unknown tool: {name}"),
            ));
        };
        Ok(match tool {
            Tool::Helper(helper) => tools::call_helper(&mut self.session, helper, args),
            Tool::Command(spec) => tools::call_command(&mut self.session, spec, args),
        })
    }
}

/// Whether the request uses the stateless revision (its `_meta` names a protocol version),
/// after checking that version is one we speak.
fn check_modern(params: &Map<String, Value>) -> Result<bool, RpcError> {
    let Some(meta) = params.get("_meta").and_then(Value::as_object) else {
        return Ok(false);
    };
    let Some(version) = meta.get(META_VERSION) else {
        return Ok(false);
    };
    let Some(version) = version.as_str() else {
        return Err(RpcError::new(
            INVALID_PARAMS,
            format!("`_meta.{META_VERSION}` must be a string"),
        ));
    };
    if !MODERN_VERSIONS.contains(&version) {
        return Err(RpcError {
            code: UNSUPPORTED_VERSION,
            message: "Unsupported protocol version".to_owned(),
            data: Some(json!({ "supported": supported_versions(), "requested": version })),
        });
    }
    if !meta
        .get(META_CLIENT_CAPABILITIES)
        .is_some_and(Value::is_object)
    {
        return Err(RpcError::new(
            INVALID_PARAMS,
            format!("`_meta.{META_CLIENT_CAPABILITIES}` must be an object"),
        ));
    }
    Ok(true)
}

/// Every revision the server speaks, newest first.
pub fn supported_versions() -> Vec<&'static str> {
    MODERN_VERSIONS
        .iter()
        .chain(LEGACY_VERSIONS)
        .copied()
        .collect()
}

fn server_info() -> Value {
    json!({ "name": app::BIN_NAME, "title": app::APP_NAME, "version": app::VERSION })
}

fn capabilities() -> Value {
    json!({ "tools": { "listChanged": false } })
}

/// The legacy handshake: answer with the client's version when we speak it, else our newest
/// legacy one (the client then decides whether to carry on).
fn initialize(params: &Map<String, Value>) -> Result<Value, RpcError> {
    let requested = match params.get("protocolVersion") {
        Some(Value::String(v)) => v.as_str(),
        _ => {
            return Err(RpcError::new(
                INVALID_PARAMS,
                "`protocolVersion` must be a string",
            ));
        }
    };
    let version = LEGACY_VERSIONS
        .iter()
        .find(|v| **v == requested)
        .or(LEGACY_VERSIONS.first())
        .copied()
        .unwrap_or_default();
    Ok(json!({
        "protocolVersion": version,
        "capabilities": capabilities(),
        "serverInfo": server_info(),
        "instructions": INSTRUCTIONS,
    }))
}

fn discover() -> Value {
    json!({
        "supportedVersions": MODERN_VERSIONS,
        "capabilities": capabilities(),
        "instructions": INSTRUCTIONS,
    })
}

/// A JSON-RPC error response.
fn error_response(id: Value, error: RpcError) -> Value {
    let mut body = json!({ "code": error.code, "message": error.message });
    if let (Some(data), Value::Object(map)) = (error.data, &mut body) {
        map.insert("data".to_owned(), data);
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": body })
}

/// Writes one message as one line. Compact JSON escapes newlines inside strings, so the line
/// never breaks.
fn write_message(output: &mut dyn Write, message: &Value) -> io::Result<()> {
    let text = serde_json::to_string(message).map_err(io::Error::from)?;
    output.write_all(text.as_bytes())?;
    output.write_all(b"\n")?;
    output.flush()
}

/// What [`read_line`] found.
enum Line {
    /// A whole line, now in the buffer.
    Read,
    /// A line over the limit, read and dropped.
    TooLong,
    /// The input ended before any byte of a new line.
    End,
}

/// Reads up to the next `\n` into `buf` (without it). A line over `max` bytes is consumed
/// and dropped, so one huge line cannot use unbounded memory.
fn read_line(input: &mut dyn BufRead, buf: &mut Vec<u8>, max: usize) -> io::Result<Line> {
    buf.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let available = match input.fill_buf() {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(match (any, too_long) {
                (false, _) => Line::End,
                (true, true) => Line::TooLong,
                (true, false) => Line::Read,
            });
        }
        any = true;
        let (take, done) = match available.iter().position(|&b| b == b'\n') {
            Some(i) => (i, true),
            None => (available.len(), false),
        };
        if !too_long {
            if buf.len().saturating_add(take) > max {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(available.get(..take).unwrap_or_default());
            }
        }
        input.consume(if done { take + 1 } else { take });
        if done {
            return Ok(if too_long { Line::TooLong } else { Line::Read });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(input: &[u8], max: usize) -> Vec<String> {
        let mut reader = io::BufReader::with_capacity(4, input);
        let mut buf = Vec::new();
        let mut out = Vec::new();
        loop {
            match read_line(&mut reader, &mut buf, max).unwrap() {
                Line::End => return out,
                Line::TooLong => out.push("<long>".to_owned()),
                Line::Read => out.push(String::from_utf8(buf.clone()).unwrap()),
            }
        }
    }

    #[test]
    fn lines_split_on_newlines_across_buffer_edges() {
        assert_eq!(lines(b"ab\ncdefgh\n\nij", 100), ["ab", "cdefgh", "", "ij"]);
        assert!(lines(b"", 100).is_empty());
    }

    #[test]
    fn long_lines_are_dropped_whole() {
        assert_eq!(
            lines(b"abcdefghij\nok\nabcdefghijk", 5),
            ["<long>", "ok", "<long>"]
        );
        assert_eq!(lines(b"abcde\n", 5), ["abcde"]);
    }

    #[test]
    fn versions_are_newest_first() {
        assert_eq!(supported_versions()[0], "2026-07-28");
        assert!(supported_versions().contains(&"2025-11-25"));
    }
}
