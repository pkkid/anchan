//! Integration tests for anchan-measure. Each area is a module in `tests/measure/`.

// Test helpers build known-good fixtures; a failure there is a test bug, so they may unwrap.
#![allow(clippy::unwrap_used)]

#[path = "measure/support.rs"]
mod support;

#[path = "measure/readout.rs"]
mod readout;
#[path = "measure/ticks.rs"]
mod ticks;
