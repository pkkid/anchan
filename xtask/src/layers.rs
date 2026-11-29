//! The `layers` check: every crate only depends on lower layers (docs/architecture.md §1).
//!
//! Stub until issue #3 lands. Replace the body of [`run`]; keep its signature so
//! `cargo xtask layers` and `cargo xtask ci` pick it up unchanged.

use crate::ci::{Ctx, StepResult};

/// Runs the check against the workspace at `ctx.root`. Return `Err` with a short reason
/// on failure and print details through `ctx.say`.
pub fn run(ctx: &Ctx) -> StepResult {
    ctx.say("layers: not implemented yet (#3), passing");
    Ok(())
}
