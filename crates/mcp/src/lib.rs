//! MCP server over the command registry: `shade mcp`.
//!
//! A stdio JSON-RPC server, written here on `serde_json` (no MCP crate). It speaks MCP
//! revision 2026-07-28 (stateless: `server/discover`, version and capabilities in each
//! request's `_meta`) and, for older clients, the `initialize` handshake of 2025-11-25,
//! 2025-06-18 and 2025-03-26. It serves tools only: the helpers `command_list`,
//! `command_run` and `command_batch`, plus one tool per registered command (see [`names`]).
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
pub use tools::hints;
