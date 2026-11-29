//! The `shade` crate's one integration test binary. Each area is a module in `tests/shade/`.

#[path = "shade/acceptance.rs"]
mod acceptance;
#[path = "shade/cli.rs"]
mod cli;
#[path = "shade/commands.rs"]
mod commands;
#[path = "shade/mcp.rs"]
mod mcp;
#[path = "shade/packaging.rs"]
mod packaging;
#[path = "shade/run.rs"]
mod run;
#[path = "shade/script.rs"]
mod script;
#[path = "shade/support.rs"]
mod support;
