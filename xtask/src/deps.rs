//! The `deps` check: third-party licences and the pure Rust rule (no C/C++ build deps, no GPL/LGPL).
//!
//! Stub until issue #4 lands. Replace the body of [`run`]; keep its signature so
//! `cargo xtask deps` and `cargo xtask ci` pick it up unchanged.

use crate::ci::{Ctx, StepResult};

/// Runs the check against the workspace at `ctx.root`. Return `Err` with a short reason
/// on failure and print details through `ctx.say`.
pub fn run(ctx: &Ctx) -> StepResult {
    ctx.say("deps: not implemented yet (#4), passing");
    Ok(())
}
