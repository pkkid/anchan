//! The `test-layout` check: tests sit at the lowest crate that fits and in the agreed places.
//!
//! Stub until issue #5 lands. Replace the body of [`run`]; keep its signature so
//! `cargo xtask test-layout` and `cargo xtask ci` pick it up unchanged.

use crate::ci::{Ctx, StepResult};

/// Runs the check against the workspace at `ctx.root`. Return `Err` with a short reason
/// on failure and print details through `ctx.say`.
pub fn run(ctx: &Ctx) -> StepResult {
    ctx.say("test-layout: not implemented yet (#5), passing");
    Ok(())
}
