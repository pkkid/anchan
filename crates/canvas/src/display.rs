//! The display list: what the UI draws over the rendered document.
//!
//! Items are in document coordinates and carry roles, never colors: the UI maps each role to
//! ui-kit tokens and widgets (docs/ux-guidelines.md §5, Handles), so the canvas stays free of
//! toolkit and theme. Items are listed bottom to top.

use anchan_core::{AnnotationId, Point, Rect};
use anchan_doc::Shape;
use anchan_doc::style::TextStyle;

use crate::handles::HandleId;

/// What the UI draws over the document, bottom to top.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayList {
    /// The items, bottom to top.
    pub items: Vec<DisplayItem>,
}

impl DisplayList {
    /// Appends an item.
    pub fn push(&mut self, item: DisplayItem) {
        self.items.push(item);
    }

    /// True when there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The handles in the list.
    pub fn handles(&self) -> impl Iterator<Item = &HandleItem> {
        self.items.iter().filter_map(|i| match i {
            DisplayItem::Handle(h) => Some(h),
            _ => None,
        })
    }
}

/// One thing to draw.
#[derive(Debug, Clone, PartialEq)]
pub enum DisplayItem {
    /// An outline around an annotation or a region.
    Outline(Outline),
    /// A selection handle: 10 screen pixels, round.
    Handle(HandleItem),
    /// A guide line (an edge snap, a rule-of-thirds line).
    Guide(Guide),
    /// The crop: dim everything in `bounds` outside `keep` (65% black), with corner brackets
    /// on `keep`.
    CropDim {
        /// The whole area that can be cropped.
        bounds: Rect,
        /// What the crop keeps.
        keep: Rect,
    },
    /// An annotation being drawn, not yet in the document. The UI renders it with the
    /// document (`snap.render`'s `draft`), so it looks exactly as it will once added.
    Preview(Box<Shape>),
    /// Text being edited in place: the UI lays out `text` with its fonts and draws the caret
    /// and selection over it.
    TextEdit(Box<TextEdit>),
}

/// Text being edited in place. Offsets are byte offsets into `text`, always on a `char`
/// boundary. The canvas cannot measure glyphs, so the UI places the caret from them.
#[derive(Debug, Clone, PartialEq)]
pub struct TextEdit {
    /// The annotation being edited, or `None` before the first character adds it.
    pub id: Option<AnnotationId>,
    /// Top left of the text box.
    pub origin: Point,
    /// The text as typed so far.
    pub text: String,
    /// The caret.
    pub caret: usize,
    /// The other end of the selection; equal to `caret` when nothing is selected.
    pub anchor: usize,
    /// The text's style, for the caret height and layout.
    pub style: TextStyle,
}

/// An outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// The path to stroke.
    pub path: OutlinePath,
    /// What it means, which picks its look.
    pub role: OutlineRole,
    /// The annotation it belongs to, if any.
    pub id: Option<AnnotationId>,
}

/// The path of an outline.
#[derive(Debug, Clone, PartialEq)]
pub enum OutlinePath {
    /// A rectangle.
    Rect(Rect),
    /// An open polyline (lines and arrows).
    Polyline(Vec<Point>),
}

/// What an outline means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineRole {
    /// A selected annotation: dashed accent.
    Selection,
    /// The annotation under the pointer: thin accent.
    Hover,
    /// The box of a drag selection.
    Marquee,
}

/// A handle to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandleItem {
    /// The annotation it belongs to.
    pub id: AnnotationId,
    /// Which handle.
    pub handle: HandleId,
    /// Its center, in document coordinates.
    pub pos: Point,
    /// A bend or other special point: drawn filled with the accent.
    pub special: bool,
}

/// A guide line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
    /// What it shows.
    pub kind: GuideKind,
}

/// What a guide shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideKind {
    /// The dragged item snapped to this line.
    Snap,
    /// A rule-of-thirds line while cropping.
    Thirds,
}
