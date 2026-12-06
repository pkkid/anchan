//! Selection handles: where each kind's handles sit and which one lies under the pointer.
//!
//! Handles are 10 screen pixels across and round (docs/ux-guidelines.md §5). Each kind has:
//!
//! | Kind | Handles |
//! |---|---|
//! | rect, oval, hide | four corners and four edge midpoints |
//! | pen, highlighter | the four corners of the stroke's box |
//! | line | start and end |
//! | arrow | start, end, and the bend point (special) |
//! | text, number | none; they move but do not resize |
//!
//! Special points are drawn filled with the accent and are tested before the others, so the
//! bend point wins where it overlaps an end.

use anchan_core::{AnnotationId, Point, Rect};
use anchan_doc::{Annotation, Document, Shape};

use crate::display::{DisplayItem, DisplayList, HandleItem, Outline, OutlinePath, OutlineRole};
use crate::hit::{TextMeasure, arrow_control, arrow_path, bounds, distance, extent};
use crate::input::View;
use crate::snapping::clamped;

/// A handle's diameter, in screen pixels.
pub const HANDLE_SIZE_PX: f64 = 10.0;

/// Extra reach around a handle, in screen pixels, so a slightly off click still grabs it.
pub const HANDLE_SLOP_PX: f64 = 2.0;

/// Which handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandleId {
    /// Top left corner.
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top right corner.
    TopRight,
    /// Middle of the right edge.
    Right,
    /// Bottom right corner.
    BottomRight,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom left corner.
    BottomLeft,
    /// Middle of the left edge.
    Left,
    /// A line's or arrow's first end.
    Start,
    /// A line's or arrow's second end.
    End,
    /// An arrow's bend point.
    Bend,
}

impl HandleId {
    /// The corners and edge midpoints, clockwise from the top left.
    pub const BOX: [HandleId; 8] = [
        HandleId::TopLeft,
        HandleId::Top,
        HandleId::TopRight,
        HandleId::Right,
        HandleId::BottomRight,
        HandleId::Bottom,
        HandleId::BottomLeft,
        HandleId::Left,
    ];

    /// The corners only.
    pub const CORNERS: [HandleId; 4] = [
        HandleId::TopLeft,
        HandleId::TopRight,
        HandleId::BottomRight,
        HandleId::BottomLeft,
    ];

    /// For a box handle, the handle on the opposite side (the anchor of a resize).
    pub fn opposite(self) -> HandleId {
        match self {
            HandleId::TopLeft => HandleId::BottomRight,
            HandleId::Top => HandleId::Bottom,
            HandleId::TopRight => HandleId::BottomLeft,
            HandleId::Right => HandleId::Left,
            HandleId::BottomRight => HandleId::TopLeft,
            HandleId::Bottom => HandleId::Top,
            HandleId::BottomLeft => HandleId::TopRight,
            HandleId::Left => HandleId::Right,
            HandleId::Start => HandleId::End,
            HandleId::End => HandleId::Start,
            HandleId::Bend => HandleId::Bend,
        }
    }

    /// Where a box handle sits on `r`. `None` for line and arrow handles.
    pub fn on_box(self, r: Rect) -> Option<Point> {
        let (x0, y0, x1, y1) = (r.x(), r.y(), r.right(), r.bottom());
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (x, y) = match self {
            HandleId::TopLeft => (x0, y0),
            HandleId::Top => (cx, y0),
            HandleId::TopRight => (x1, y0),
            HandleId::Right => (x1, cy),
            HandleId::BottomRight => (x1, y1),
            HandleId::Bottom => (cx, y1),
            HandleId::BottomLeft => (x0, y1),
            HandleId::Left => (x0, cy),
            HandleId::Start | HandleId::End | HandleId::Bend => return None,
        };
        Some(clamped(x, y))
    }
}

/// The handles of one annotation, in drawing order (special points last, so on top).
pub fn handles_of(annotation: &Annotation) -> Vec<HandleItem> {
    let id = annotation.id;
    let item = |handle, pos, special| HandleItem {
        id,
        handle,
        pos,
        special,
    };
    let on_box = |r: Rect, ids: &[HandleId]| -> Vec<HandleItem> {
        ids.iter()
            .filter_map(|&h| h.on_box(r).map(|p| item(h, p, false)))
            .collect()
    };
    match &annotation.shape {
        Shape::Rect { rect, .. } | Shape::Oval { rect, .. } | Shape::Hide { rect, .. } => {
            on_box(*rect, &HandleId::BOX)
        }
        Shape::Pen { points, .. } | Shape::Highlighter { points, .. } => {
            on_box(extent(points.as_slice()), &HandleId::CORNERS)
        }
        Shape::Line { start, end, .. } => vec![
            item(HandleId::Start, *start, false),
            item(HandleId::End, *end, false),
        ],
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => vec![
            item(HandleId::Start, *start, false),
            item(HandleId::End, *end, false),
            item(
                HandleId::Bend,
                arrow_control(*start, *end, *control, style.path),
                true,
            ),
        ],
        Shape::Text { .. } | Shape::Number { .. } => Vec::new(),
    }
}

/// The handle under `p`, within `reach` document pixels (the handle radius plus slop, over the
/// zoom). Handles exist only while exactly one annotation is selected (ids not in the
/// document do not count). Special points win over the others, then the nearest.
pub fn handle_at(
    doc: &Document,
    selected: &[AnnotationId],
    p: Point,
    reach: f64,
) -> Option<HandleItem> {
    let only = single(doc, selected)?;
    let mut hs = handles_of(only);
    hs.sort_by(|x, y| {
        y.special
            .cmp(&x.special)
            .then(distance(x.pos, p).total_cmp(&distance(y.pos, p)))
    });
    hs.into_iter().find(|h| distance(h.pos, p) <= reach)
}

/// The one selected annotation, when exactly one id in `selected` is in the document.
fn single<'a>(doc: &'a Document, selected: &[AnnotationId]) -> Option<&'a Annotation> {
    let mut it = doc
        .annotations()
        .iter()
        .filter(|a| selected.contains(&a.id));
    match (it.next(), it.next()) {
        (Some(a), None) => Some(a),
        _ => None,
    }
}

/// The reach of a handle in document pixels at `view`'s zoom.
pub fn reach(view: View) -> f64 {
    view.doc_len(HANDLE_SIZE_PX / 2.0 + HANDLE_SLOP_PX)
}

/// The selection outline and handles for the `selected` annotations, appended to `out`.
/// Every selected annotation gets an outline; handles are drawn only for a single selection,
/// since a group moves but does not resize.
pub fn selection_display(
    doc: &Document,
    selected: &[AnnotationId],
    measure: &dyn TextMeasure,
    out: &mut DisplayList,
) {
    for a in doc
        .annotations()
        .iter()
        .filter(|a| selected.contains(&a.id))
    {
        out.push(DisplayItem::Outline(Outline {
            path: outline_path(&a.shape, measure),
            role: OutlineRole::Selection,
            id: Some(a.id),
        }));
    }
    if let Some(only) = single(doc, selected) {
        for h in handles_of(only) {
            out.push(DisplayItem::Handle(h));
        }
    }
}

/// The outline drawn around `shape` when it is selected or hovered: its path for lines and
/// arrows, else its box.
pub(crate) fn outline_path(shape: &Shape, measure: &dyn TextMeasure) -> OutlinePath {
    match shape {
        Shape::Line { start, end, .. } => OutlinePath::Polyline(vec![*start, *end]),
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => OutlinePath::Polyline(arrow_path(*start, *end, *control, style.path)),
        shape => OutlinePath::Rect(bounds(shape, measure)),
    }
}
