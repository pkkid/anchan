//! Integration tests for anchan-render. Each area is a module in `tests/render/`.
// Helpers outside `#[test]` fns (the fingerprint harness, fixtures) may unwrap and panic too.
#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "render/annot_text.rs"]
mod annot_text;
#[path = "render/codec.rs"]
mod codec;
#[path = "render/frame.rs"]
mod frame;
#[path = "render/hide.rs"]
mod hide;
#[path = "render/pipeline.rs"]
mod pipeline;
#[path = "render/shapes.rs"]
mod shapes;
#[path = "render/support.rs"]
mod support;
#[path = "render/text.rs"]
mod text;
