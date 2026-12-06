//! The `anchan` crate's one integration test binary. Each area is a module in `tests/anchan/`.

#[path = "anchan/acceptance.rs"]
mod acceptance;
#[path = "anchan/cli.rs"]
mod cli;
#[path = "anchan/commands.rs"]
mod commands;
#[path = "anchan/launch.rs"]
mod launch;
#[path = "anchan/mcp.rs"]
mod mcp;
#[path = "anchan/packaging.rs"]
mod packaging;
#[path = "anchan/pick.rs"]
mod pick;
#[path = "anchan/ruler.rs"]
mod ruler;
#[path = "anchan/run.rs"]
mod run;
#[path = "anchan/script.rs"]
mod script;
#[path = "anchan/snap.rs"]
mod snap;
#[path = "anchan/support.rs"]
mod support;
