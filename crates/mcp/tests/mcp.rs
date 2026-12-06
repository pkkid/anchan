//! The `anchan-mcp` crate's one integration test binary. Each area is a module in `tests/mcp/`.

#[cfg(test)]
#[path = "mcp/hostile.rs"]
mod hostile;
#[cfg(test)]
#[path = "mcp/protocol.rs"]
mod protocol;
#[cfg(test)]
#[path = "mcp/support.rs"]
mod support;
#[cfg(test)]
#[path = "mcp/tools.rs"]
mod tools;
