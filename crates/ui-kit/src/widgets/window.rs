//! Top-level window chrome (docs/ux-guidelines.md §2): Shade draws its own decorations, so it
//! also draws the window's shape and its resize edges.
//!
//! - The window is transparent. Its background is a rounded rectangle with
//!   [`Radii::toplevel`](crate::tokens::Radii) corners and a thin `border` outline, square
//!   while the window is maximized or full screen ([`is_rounded`]).
//! - egui clips only to rectangles, so whatever paints into a corner rounds that corner
//!   itself: the header bar its top corners, the bottom panels the bottom ones. [`radius`]
//!   gives them the radius to use.
//! - [`resize_edges`] puts an invisible band along every edge and corner, inside the window,
//!   with the matching resize cursor. A press there reports the direction, and the app sends
//!   `ViewportCommand::BeginResize` with it: an undecorated window gets no edges from GNOME on
//!   Wayland. A maximized or full screen window has none.

use egui::{
    Area, Color32, Context, CornerRadius, CursorIcon, Order, Painter, PointerButton, Pos2, Rect,
    ResizeDirection, Sense, Stroke, StrokeKind, Ui,
};

use crate::Tokens;

/// How far into the window, from each edge, a press starts a resize. Inside the header bar's
/// padding, so it never covers a window button.
pub const RESIZE_BAND: f32 = 6.0;

/// How far along an edge, from a corner, a press resizes from that corner instead.
pub const RESIZE_CORNER: f32 = 16.0;

/// Whether the window `ctx` is drawing has rounded corners and resize edges: it is not
/// maximized or full screen. Tiled windows are not reported by the windowing layer, so they
/// keep their rounded corners.
pub fn is_rounded(ctx: &Context) -> bool {
    ctx.input(|i| {
        let info = i.viewport();
        info.maximized != Some(true) && info.fullscreen != Some(true)
    })
}

/// The corner radius of a top-level window: [`Radii::toplevel`](crate::tokens::Radii) when
/// `rounded`, else square.
pub fn radius(tokens: &Tokens, rounded: bool) -> u8 {
    if rounded { tokens.radii.toplevel } else { 0 }
}

/// Fills the window `rect` with `fill`, in the window's shape.
pub fn background(painter: &Painter, rect: Rect, tokens: &Tokens, fill: Color32, rounded: bool) {
    painter.rect_filled(rect, CornerRadius::same(radius(tokens, rounded)), fill);
}

/// The window's thin outline, drawn over its content. A maximized or full screen window has
/// none: the screen edge is its edge.
pub fn border(painter: &Painter, rect: Rect, tokens: &Tokens, rounded: bool) {
    if !rounded {
        return;
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius(tokens, true)),
        Stroke::new(1.0, tokens.colors.border),
        StrokeKind::Inside,
    );
}

/// The resize direction a press at `pos` starts in a window over `rect`, if `pos` is in its
/// resize band.
pub fn edge_at(rect: Rect, pos: Pos2) -> Option<ResizeDirection> {
    if !rect.contains(pos) {
        return None;
    }
    let near = |d: f32, reach: f32| d < reach;
    let (left, right) = (pos.x - rect.min.x, rect.max.x - pos.x);
    let (top, bottom) = (pos.y - rect.min.y, rect.max.y - pos.y);
    if [left, right, top, bottom]
        .into_iter()
        .all(|d| !near(d, RESIZE_BAND))
    {
        return None;
    }
    let west = near(left, RESIZE_CORNER) && left <= right;
    let east = near(right, RESIZE_CORNER) && right < left;
    let north = near(top, RESIZE_CORNER) && top <= bottom;
    let south = near(bottom, RESIZE_CORNER) && bottom < top;
    // A corner needs the pointer in the band of one of its edges and near the other.
    let corner = |a: f32, b: f32| near(a, RESIZE_BAND) || near(b, RESIZE_BAND);
    Some(match (north, south, west, east) {
        (true, _, true, _) if corner(top, left) => ResizeDirection::NorthWest,
        (true, _, _, true) if corner(top, right) => ResizeDirection::NorthEast,
        (_, true, true, _) if corner(bottom, left) => ResizeDirection::SouthWest,
        (_, true, _, true) if corner(bottom, right) => ResizeDirection::SouthEast,
        _ => {
            let nearest = left.min(right).min(top).min(bottom);
            if nearest == top {
                ResizeDirection::North
            } else if nearest == bottom {
                ResizeDirection::South
            } else if nearest == left {
                ResizeDirection::West
            } else {
                ResizeDirection::East
            }
        }
    })
}

/// The pointer cursor for resizing in `dir`.
pub fn cursor(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

/// The invisible resize band around the window over `rect`. Each edge is its own small area
/// on the tooltip layer, so the band stays above overlays such as a sidebar or a popover that
/// reaches the edge, while everything inside the band keeps its own input. Shows the resize cursor over the band and returns
/// the direction of a press on it; nothing while the window is maximized or full screen.
pub fn resize_edges(ui: &mut Ui, rect: Rect) -> Option<ResizeDirection> {
    if !is_rounded(ui.ctx()) {
        return None;
    }
    let b = RESIZE_BAND.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let strips = [
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + b)),
        Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - b), rect.max),
        Rect::from_min_max(rect.min, Pos2::new(rect.min.x + b, rect.max.y)),
        Rect::from_min_max(Pos2::new(rect.max.x - b, rect.min.y), rect.max),
    ];
    let mut pressed = None;
    for (i, strip) in strips.into_iter().enumerate() {
        let id = ui.scope_id().with(("shade-resize-edge", i));
        let area = Area::new(id)
            .order(Order::Tooltip)
            .fixed_pos(strip.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                let (_, response) = ui.allocate_exact_size(strip.size(), Sense::drag());
                response
            });
        let response = area.inner;
        if let Some(dir) = response.hover_pos().and_then(|p| edge_at(rect, p)) {
            ui.ctx().set_cursor_icon(cursor(dir));
        }
        if response.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            pressed = pressed.or(origin.and_then(|p| edge_at(rect, p)));
        }
    }
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn window() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0))
    }

    #[test]
    fn edges_and_corners_resolve_to_their_direction() {
        let r = window();
        let cases = [
            (pos2(200.0, 2.0), Some(ResizeDirection::North)),
            (pos2(200.0, 298.0), Some(ResizeDirection::South)),
            (pos2(2.0, 150.0), Some(ResizeDirection::West)),
            (pos2(398.0, 150.0), Some(ResizeDirection::East)),
            (pos2(1.0, 1.0), Some(ResizeDirection::NorthWest)),
            (pos2(12.0, 2.0), Some(ResizeDirection::NorthWest)),
            (pos2(2.0, 12.0), Some(ResizeDirection::NorthWest)),
            (pos2(398.0, 2.0), Some(ResizeDirection::NorthEast)),
            (pos2(2.0, 298.0), Some(ResizeDirection::SouthWest)),
            (pos2(398.0, 298.0), Some(ResizeDirection::SouthEast)),
            (pos2(30.0, 2.0), Some(ResizeDirection::North)),
            (pos2(200.0, 150.0), None),
            (pos2(10.0, 10.0), None),
            (pos2(-1.0, 10.0), None),
        ];
        for (pos, want) in cases {
            assert_eq!(edge_at(r, pos), want, "{pos:?}");
        }
    }

    #[test]
    fn every_direction_has_its_cursor() {
        assert_eq!(cursor(ResizeDirection::North), CursorIcon::ResizeNorth);
        assert_eq!(
            cursor(ResizeDirection::SouthWest),
            CursorIcon::ResizeSouthWest
        );
    }
}
