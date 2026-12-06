//! The Snap document: source image, frame settings, ordered annotations and invertible
//! operations.
//!
//! A [`Document`] is the source image plus [`FrameSettings`], two crops, a rotation and an
//! ordered list of [`Annotation`]s whose geometry is in source-image pixels
//! (docs/architecture.md §6). Every change is an [`Op`] applied by [`Document::apply`], which
//! returns the op that undoes it exactly. Documents serialize to the `.anchan` JSON format with
//! the source image embedded as PNG ([`Document::to_anchan`], [`Document::from_anchan`]).
//!
//! The crate does no I/O and no rendering; `anchan-render` draws a document and `anchan-fs`
//! writes it.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod annotation;
pub mod document;
pub mod file;
pub mod frame;
pub mod ops;
pub mod style;

pub use annotation::{Annotation, AnnotationKind, Points, Shape, Text};
pub use document::{Crop, CropTarget, Document, Rotation};
pub use file::EmbeddedImage;
pub use frame::{
    Aspect, Background, Border, FrameSettings, Gradient, GradientKind, Shadow, Stop, Stops,
};
pub use ops::{FrameField, Op, ReorderTo};
