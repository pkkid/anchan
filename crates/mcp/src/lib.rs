//! MCP server over the command registry: `anchan mcp`.
//!
//! A stdio JSON-RPC server, written here on `serde_json` (no MCP crate). It speaks MCP
//! revision 2026-07-28 (stateless: `server/discover`, version and capabilities in each
//! request's `_meta`) and, for older clients, the `initialize` handshake of 2025-11-25 and
//! 2025-06-18. It serves tools only: the helpers `command_list`, `command_run`,
//! `command_batch`, `doc_inspect` and `render_preview`, plus one tool per registered command
//! (see [`names`]).
//! Every tool result carries the execute envelope.
//!
//! See the crate README for the full behaviour.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod names;
pub mod server;
pub mod testing;
mod tools;

pub use names::{Helper, Tool, ToolTable, tool_name};
pub use server::{RpcError, Server};
pub use tools::{PREVIEW_DEFAULT_SIZE, PREVIEW_MAX_BASE64, PREVIEW_MAX_SIZE, hints};
