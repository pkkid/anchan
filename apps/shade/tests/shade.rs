//! The `shade` crate's one integration test binary. Each area is a module in `tests/shade/`.

#[path = "shade/acceptance.rs"]
mod acceptance;
#[path = "shade/cli.rs"]
mod cli;
#[path = "shade/commands.rs"]
mod commands;
#[path = "shade/launch.rs"]
mod launch;
#[path = "shade/mcp.rs"]
mod mcp;
#[path = "shade/packaging.rs"]
mod packaging;
#[path = "shade/pick.rs"]
mod pick;
#[path = "shade/ruler.rs"]
mod ruler;
#[path = "shade/run.rs"]
mod run;
#[path = "shade/script.rs"]
mod script;
#[path = "shade/snap.rs"]
mod snap;
#[path = "shade/support.rs"]
mod support;
