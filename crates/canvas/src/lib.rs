//! Toolkit-agnostic editor controller: tool state machines, hit testing, handles and snapping.
//!
//! The UI feeds abstract [`Input`] events (pointer, key, wheel, in document coordinates) to a
//! [`Controller`] along with a [`Context`] built from session state (the document, the
//! selection, the active tool and the [`View`]). The controller routes each event to the
//! active [`Tool`] and returns the `{ id, params }` [`Command`]s to run through
//! `Session::execute`, plus a [`DisplayList`] of overlays (outlines, handles, guides, the crop
//! dim) for the UI to draw. The crate never changes the document itself and knows nothing of
//! egui or the desktop (docs/architecture.md §1).
//!
//! - [`input`]: events, modifiers and the view transform.
//! - [`tool`]: the [`Tool`] trait, [`ToolId`]s, [`Command`] and [`Context`].
//! - [`controller`]: drags and their coalesce keys, Esc, shared keys.
//! - [`hit`]: hit testing for every annotation kind.
//! - [`handles`]: selection handles.
//! - [`snapping`]: 15 degree angles, squares and circles, from the center, image edges.
//! - [`display`]: the display list.
//! - [`tools`]: the tools themselves and the [`tools::factory`] that builds them.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod controller;
pub mod display;
pub mod handles;
pub mod hit;
pub mod input;
pub mod snapping;
pub mod tool;
pub mod tools;

pub use controller::{Controller, Output};
pub use display::{DisplayItem, DisplayList};
pub use input::{Button, Input, Key, Modifiers, Pos, View};
pub use tool::{Command, Context, Tool, ToolCx, ToolId};
