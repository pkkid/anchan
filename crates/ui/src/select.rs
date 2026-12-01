//! Snap's area selector (docs/ux-guidelines.md §7 Snap, docs/product.md §2 Capture): a
//! full-screen window over the frozen desktop of the monitor it is on, where the user drags
//! out the area to capture.
//!
//! The app shows it as its own viewport while `cx.session().selection()` is `Some` (after
//! `snap.capture` in `area` or `screen` mode) and calls [`show`] with the window's whole area
//! and the frozen desktop's pixels of its monitor ([`crate::monitor`]), mapped 1:1 onto the
//! window. Escape resolves through the keymap (`select` context) to `snap.select.cancel`;
//! closing the window cancels too.
//!
//! - A drag outside the selection draws a new one; a drag inside moves it; the square handles
//!   on its corners and sides resize it. A click outside clears it.
//! - Arrows move it 1 px, Shift+arrows 10 px, kept on the monitor.
//! - Enter, or a double-click inside it, runs `snap.select.commit { rect }`.
//! - The outside is dimmed, the selection has a 1 px accent outline, a pill reads its size in
//!   pixels, and a small magnifier beside the pointer shows the pixels under it.
//!
//! In `screen` mode nothing is chosen: as soon as the monitor is known the selector commits
//! its whole area, so a full-screen capture is the current monitor only.
//!
//! The selection is in pixels of the frozen desktop, edges on pixel boundaries.

use egui::{
    Align, Color32, ColorImage, CursorIcon, Id, Key, Layout, Modifiers, Pos2, Rect, Role, Sense,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::json;
use shade_core::PixelRect;
use shade_engine::SelectMode;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::checker::{ink, paper};
use shade_ui_kit::widgets::pill::{Hint, HintBar, PILL_HEIGHT, ValuePill};

use crate::dispatch::Cx;
use crate::magnifier::{self, Lens, RING};
use crate::monitor::Mapping;

/// The accessible name of the selector surface (it takes the drags).
pub const LABEL: &str = "Select area";
/// How far Shift+arrows move the selection, in pixels.
pub const BIG_NUDGE: i64 = 10;
/// Side of a handle square, in points.
pub const HANDLE: f32 = 7.0;
/// Diameter of the magnifier beside the pointer.
pub const LENS: f32 = 120.0;
/// Pixels across that magnifier.
pub const LENS_CELLS: usize = 15;

/// How near a handle a press grabs it, in points (half the side of its hit square).
const HIT: f32 = 8.0;
/// Gap from the pointer to the magnifier's edge.
const LENS_GAP: f32 = 24.0;
/// Gap between the selection and its size pill.
const GAP: f32 = 8.0;
/// Margin of the hint bar from the window's edges.
const EDGE: f32 = 24.0;

/// A selection: pixel edges of the frozen desktop, right and bottom exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sel {
    /// Left edge.
    pub x0: i64,
    /// Top edge.
    pub y0: i64,
    /// Right edge (exclusive).
    pub x1: i64,
    /// Bottom edge (exclusive).
    pub y1: i64,
}

impl Sel {
    /// The selection between two corners, in any order; `None` when it holds no pixel.
    pub fn between(a: (i64, i64), b: (i64, i64)) -> Option<Sel> {
        let s = Sel {
            x0: a.0.min(b.0),
            y0: a.1.min(b.1),
            x1: a.0.max(b.0),
            y1: a.1.max(b.1),
        };
        (s.x1 > s.x0 && s.y1 > s.y0).then_some(s)
    }

    /// The whole of `area`; `None` when it holds no pixel.
    pub fn whole(area: PixelRect) -> Option<Sel> {
        let (x, y) = (i64::from(area.x), i64::from(area.y));
        Sel::between(
            (x, y),
            (x + i64::from(area.width), y + i64::from(area.height)),
        )
    }

    /// Where it shows in the window.
    fn on(&self, map: &Mapping) -> Rect {
        map.rect_of(self.x0, self.y0, self.x1, self.y1)
    }

    /// Width in pixels.
    pub fn width(&self) -> i64 {
        self.x1 - self.x0
    }

    /// Height in pixels.
    pub fn height(&self) -> i64 {
        self.y1 - self.y0
    }

    /// As a rectangle for `snap.select.commit`.
    pub fn rect(&self) -> Option<PixelRect> {
        Some(PixelRect {
            x: i32::try_from(self.x0).ok()?,
            y: i32::try_from(self.y0).ok()?,
            width: u32::try_from(self.width()).ok()?,
            height: u32::try_from(self.height()).ok()?,
        })
    }

    /// Moved by `(dx, dy)` pixels, kept inside `bounds` (left, top, right, bottom).
    pub fn moved(&self, dx: i64, dy: i64, bounds: (i64, i64, i64, i64)) -> Sel {
        let (l, t, r, b) = bounds;
        let dx = dx.clamp(l - self.x0, (r - self.x1).max(l - self.x0));
        let dy = dy.clamp(t - self.y0, (b - self.y1).max(t - self.y0));
        Sel {
            x0: self.x0 + dx,
            y0: self.y0 + dy,
            x1: self.x1 + dx,
            y1: self.y1 + dy,
        }
    }

    /// With the edges `grip` holds moved to `to`. Edges that cross swap over; a resize to no
    /// pixels keeps the selection as it was.
    pub fn resized(&self, grip: Grip, to: (i64, i64)) -> Sel {
        let (mut x0, mut y0, mut x1, mut y1) = (self.x0, self.y0, self.x1, self.y1);
        let (west, east, north, south) = grip.edges();
        if west {
            x0 = to.0;
        }
        if east {
            x1 = to.0;
        }
        if north {
            y0 = to.1;
        }
        if south {
            y1 = to.1;
        }
        Sel::between((x0, y0), (x1, y1)).unwrap_or(*self)
    }
}

/// What a press on the selection holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// The inside: moves it.
    Move,
    /// Top-left handle.
    NorthWest,
    /// Top handle.
    North,
    /// Top-right handle.
    NorthEast,
    /// Right handle.
    East,
    /// Bottom-right handle.
    SouthEast,
    /// Bottom handle.
    South,
    /// Bottom-left handle.
    SouthWest,
    /// Left handle.
    West,
}

impl Grip {
    /// Every handle, corners first (they win where handles overlap on a small selection).
    const HANDLES: [Grip; 8] = [
        Grip::NorthWest,
        Grip::NorthEast,
        Grip::SouthEast,
        Grip::SouthWest,
        Grip::North,
        Grip::East,
        Grip::South,
        Grip::West,
    ];

    /// Which edges it moves: (west, east, north, south).
    fn edges(self) -> (bool, bool, bool, bool) {
        match self {
            Grip::Move => (false, false, false, false),
            Grip::NorthWest => (true, false, true, false),
            Grip::North => (false, false, true, false),
            Grip::NorthEast => (false, true, true, false),
            Grip::East => (false, true, false, false),
            Grip::SouthEast => (false, true, false, true),
            Grip::South => (false, false, false, true),
            Grip::SouthWest => (true, false, false, true),
            Grip::West => (true, false, false, false),
        }
    }

    /// The handle's center on the selection's window rectangle.
    fn anchor(self, r: Rect) -> Pos2 {
        let (west, east, north, south) = self.edges();
        let x = if west {
            r.left()
        } else if east {
            r.right()
        } else {
            r.center().x
        };
        let y = if north {
            r.top()
        } else if south {
            r.bottom()
        } else {
            r.center().y
        };
        pos2(x, y)
    }

    /// Whether the handle shows: side handles only when the selection is long enough.
    fn shown(self, r: Rect) -> bool {
        match self {
            Grip::North | Grip::South => r.width() >= 3.0 * HANDLE,
            Grip::East | Grip::West => r.height() >= 3.0 * HANDLE,
            Grip::Move => false,
            _ => true,
        }
    }

    /// The pointer over it, or while it is held.
    fn cursor(self) -> CursorIcon {
        match self {
            Grip::Move => CursorIcon::Move,
            Grip::North | Grip::South => CursorIcon::ResizeVertical,
            Grip::East | Grip::West => CursorIcon::ResizeHorizontal,
            Grip::NorthWest | Grip::SouthEast => CursorIcon::ResizeNwSe,
            Grip::NorthEast | Grip::SouthWest => CursorIcon::ResizeNeSw,
        }
    }
}

/// What a press at `pos` holds on `sel` (drawn at `r` in the window): a handle, the inside,
/// or nothing (a new selection).
fn grip_at(sel: Option<Rect>, pos: Pos2) -> Option<Grip> {
    let r = sel?;
    Grip::HANDLES
        .into_iter()
        .filter(|g| g.shown(r))
        .find(|g| {
            let d = pos - g.anchor(r);
            d.x.abs() <= HIT && d.y.abs() <= HIT
        })
        .or_else(|| r.contains(pos).then_some(Grip::Move))
}

/// A drag in progress.
#[derive(Debug, Clone, Copy)]
struct Drag {
    /// What it holds; `None` draws a new selection.
    grip: Option<Grip>,
    /// Where the press was, in the window.
    origin: Pos2,
    /// The selection when it started.
    start: Option<Sel>,
}

/// The selector's view state.
#[derive(Clone, Default)]
struct State {
    /// The pass this state was last shown in; a gap means the selector closed in between.
    pass: u64,
    sel: Option<Sel>,
    drag: Option<Drag>,
    /// A `screen` selection was committed already.
    committed: bool,
    /// The frozen monitor as a texture, with the key it was made for.
    backdrop: Option<(BackdropKey, TextureHandle)>,
}

/// Identifies a frozen image and area cheaply: its buffer address and the area.
type BackdropKey = (usize, PixelRect);

/// Draws the selector over `rect` and handles its input. `area` is the frozen desktop's
/// pixels of the monitor the window is on; while it is `None` nothing is drawn.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx, area: Option<PixelRect>) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("shade-select");
    let Some(mode) = cx.session().selection().map(|s| s.mode()) else {
        return;
    };
    let Some(area) = area.filter(|a| a.width > 0 && a.height > 0) else {
        // Look again soon: the compositor places the window in a frame or two.
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    let mut state: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if state.pass + 1 < pass || state.pass > pass {
        state = State::default();
    }
    state.pass = pass;
    let map = Mapping {
        window: rect,
        pixels: area,
    };
    let response = ui.interact(rect, id.with("surface"), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, LABEL));

    let commit = match mode {
        SelectMode::Screen if !state.committed => Sel::whole(area),
        SelectMode::Screen => None,
        SelectMode::Area => handle_input(&ctx, &response, &map, &mut state),
    };
    let t = cx.tokens;
    backdrop(ui, cx, &mut state, &map);
    // The capture runs a frame later (`Dispatcher::pump`); a second Enter before then is
    // dropped rather than capturing twice.
    if let Some(rect) = commit
        .and_then(|s| s.rect())
        .filter(|_| cx.busy().is_none())
    {
        state.committed = true;
        let _ = cx.run("snap.select.commit", json!({ "rect": rect }));
    }
    ctx.data_mut(|d| d.insert_temp(id, state.clone()));
    if mode == SelectMode::Screen {
        return;
    }

    let painter = ui.painter_at(rect);
    let shown = state.sel.map(|s| s.on(&map));
    let dim = ink(&t).gamma_multiply(0.5);
    match shown {
        None => {
            painter.rect_filled(rect, 0.0, dim);
        }
        Some(r) => {
            for part in around(rect, r) {
                painter.rect_filled(part, 0.0, dim);
            }
            let hair = 1.0 / ctx.pixels_per_point();
            let accent = t.colors.accent_bg;
            painter.rect_stroke(r, 0.0, Stroke::new(hair, accent), StrokeKind::Outside);
            for grip in Grip::HANDLES.into_iter().filter(|g| g.shown(r)) {
                let h = Rect::from_center_size(grip.anchor(r), Vec2::splat(HANDLE));
                painter.rect_filled(h, 0.0, paper(&t));
                painter.rect_stroke(h, 0.0, Stroke::new(hair, accent), StrokeKind::Inside);
            }
        }
    }

    let hover = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|p| rect.contains(*p));
    let holding = state.drag.map(|d| d.grip);
    let cursor = match holding {
        Some(Some(grip)) => grip.cursor(),
        Some(None) => CursorIcon::Crosshair,
        None => hover
            .and_then(|p| grip_at(shown, p))
            .map_or(CursorIcon::Crosshair, Grip::cursor),
    };
    ctx.set_cursor_icon(cursor);

    if let (Some(sel), Some(r)) = (state.sel, shown) {
        size_pill(ui, &t, rect, r, &sel);
    }
    if state.drag.is_none() {
        hint_bar(ui, &t, rect, state.sel.is_some());
    }
    if let Some(pos) = hover.filter(|_| holding != Some(Some(Grip::Move)))
        && let Some(selection) = cx.session().selection()
    {
        let lens = Lens {
            image: selection.image(),
            clip: area,
            pixel: map.pixel(map.pixel_at(pos)),
            cells: LENS_CELLS,
            diameter: LENS,
        };
        magnifier::paint(ui, &t, id, lens_center(rect, pos), lens);
    }
}

/// The parts of `screen` outside `inner`: above, below, left and right of it. The crop's dim
/// on the Snap stage uses it too.
pub(crate) fn around(screen: Rect, inner: Rect) -> [Rect; 4] {
    let inner = inner.intersect(screen);
    [
        Rect::from_min_max(screen.min, pos2(screen.right(), inner.top())),
        Rect::from_min_max(pos2(screen.left(), inner.bottom()), screen.max),
        Rect::from_min_max(
            pos2(screen.left(), inner.top()),
            pos2(inner.left(), inner.bottom()),
        ),
        Rect::from_min_max(
            pos2(inner.right(), inner.top()),
            pos2(screen.right(), inner.bottom()),
        ),
    ]
}

/// Where the magnifier goes for a pointer at `pos`: below and right of it, flipped to the
/// other side of the pointer near the right and bottom edges.
fn lens_center(screen: Rect, pos: Pos2) -> Pos2 {
    let off = LENS_GAP + LENS / 2.0 + RING;
    let x = if pos.x + off + LENS / 2.0 + RING > screen.right() {
        pos.x - off
    } else {
        pos.x + off
    };
    let y = if pos.y + off + LENS / 2.0 + RING > screen.bottom() {
        pos.y - off
    } else {
        pos.y + off
    };
    pos2(x, y)
}

/// The pixel edge nearest a window point, kept on the monitor.
fn edge_at(map: &Mapping, pos: Pos2) -> (i64, i64) {
    let p = map.pixel_at(pos);
    let (l, t, r, b) = map.edges();
    (
        (p.x.round() as i64).clamp(l, r),
        (p.y.round() as i64).clamp(t, b),
    )
}

/// Drags, clicks and keys. Returns the selection to commit.
fn handle_input(
    ctx: &egui::Context,
    response: &egui::Response,
    map: &Mapping,
    state: &mut State,
) -> Option<Sel> {
    let shown = state.sel.map(|s| s.on(map));
    if response.drag_started() {
        let origin = ctx
            .input(|i| i.pointer.press_origin())
            .or(response.interact_pointer_pos())
            .unwrap_or(map.window.center());
        state.drag = Some(Drag {
            grip: grip_at(shown, origin),
            origin,
            start: state.sel,
        });
    }
    if let (Some(drag), Some(pos)) = (state.drag, response.interact_pointer_pos())
        && (response.dragged() || response.drag_stopped())
    {
        state.sel = match (drag.grip, drag.start) {
            (Some(Grip::Move), Some(start)) => {
                let d = map.pixel_at(pos) - map.pixel_at(drag.origin);
                Some(start.moved(d.x.round() as i64, d.y.round() as i64, map.edges()))
            }
            (Some(grip), Some(start)) => Some(start.resized(grip, edge_at(map, pos))),
            _ => Sel::between(edge_at(map, drag.origin), edge_at(map, pos)),
        };
    }
    if response.drag_stopped() {
        state.drag = None;
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && grip_at(shown, pos).is_none()
    {
        state.sel = None;
    }
    let double = response.double_clicked()
        && response
            .interact_pointer_pos()
            .is_some_and(|p| shown.is_some_and(|r| r.contains(p)));

    let (nudge, enter) = ctx.input_mut(|i| {
        let mut nudge = (0i64, 0i64);
        for (key, (dx, dy)) in [
            (Key::ArrowLeft, (-1, 0)),
            (Key::ArrowRight, (1, 0)),
            (Key::ArrowUp, (0, -1)),
            (Key::ArrowDown, (0, 1)),
        ] {
            while i.consume_key(Modifiers::SHIFT, key) {
                nudge = (nudge.0 + dx * BIG_NUDGE, nudge.1 + dy * BIG_NUDGE);
            }
            while i.consume_key(Modifiers::NONE, key) {
                nudge = (nudge.0 + dx, nudge.1 + dy);
            }
        }
        (nudge, i.consume_key(Modifiers::NONE, Key::Enter))
    });
    if let Some(sel) = state.sel
        && nudge != (0, 0)
    {
        state.sel = Some(sel.moved(nudge.0, nudge.1, map.edges()));
    }
    if enter || double { state.sel } else { None }
}

/// The frozen monitor, drawn 1:1 over the window. Its texture is made once per selection.
fn backdrop(ui: &Ui, cx: &Cx, state: &mut State, map: &Mapping) {
    let Some(selection) = cx.session().selection() else {
        return;
    };
    let image = selection.image();
    let key = (image.pixels().as_ptr() as usize, map.pixels);
    let texture = match &state.backdrop {
        Some((k, tex)) if *k == key => Some(tex.clone()),
        _ => image.crop(map.pixels).and_then(|crop| {
            let size = [
                usize::try_from(crop.width()).ok()?,
                usize::try_from(crop.height()).ok()?,
            ];
            let pixels = ColorImage::from_rgba_unmultiplied(size, crop.pixels());
            let tex = ui
                .ctx()
                .load_texture("shade-select-frozen", pixels, TextureOptions::NEAREST);
            state.backdrop = Some((key, tex.clone()));
            Some(tex)
        }),
    };
    if let Some(texture) = texture {
        ui.painter_at(map.window).image(
            texture.id(),
            map.window,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// `W × H` in pixels, below the selection, or above it, or inside it when neither fits.
fn size_pill(ui: &mut Ui, t: &Tokens, screen: Rect, r: Rect, sel: &Sel) {
    let text = format!("{} \u{d7} {}", sel.width(), sel.height());
    let below = r.bottom() + GAP + PILL_HEIGHT <= screen.bottom() - EDGE;
    let above = r.top() - GAP - PILL_HEIGHT >= screen.top();
    let top = if below {
        r.bottom() + GAP
    } else if above {
        r.top() - GAP - PILL_HEIGHT
    } else {
        r.bottom() - GAP - PILL_HEIGHT
    };
    let half = 120.0;
    let x = r.center().x.clamp(
        screen.left() + half,
        (screen.right() - half).max(screen.left() + half),
    );
    let rect = Rect::from_center_size(
        pos2(x, top + PILL_HEIGHT / 2.0),
        vec2(2.0 * half, PILL_HEIGHT),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
    );
    ValuePill::new(t, text).show(&mut child);
}

/// The bottom-center key hints.
fn hint_bar(ui: &mut Ui, t: &Tokens, screen: Rect, selected: bool) {
    let mut hints = vec![Hint {
        keys: &["Drag"],
        verb: "select",
    }];
    if selected {
        hints.push(Hint {
            keys: &["Arrows"],
            verb: "move",
        });
        hints.push(Hint {
            keys: &["Enter"],
            verb: "capture",
        });
    }
    hints.push(Hint {
        keys: &["Esc"],
        verb: "cancel",
    });
    let rect = screen.shrink2(vec2(EDGE, EDGE));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::bottom_up(Align::Center)),
    );
    HintBar::new(t, &hints).show(&mut child);
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: (i64, i64, i64, i64) = (0, 0, 100, 50);

    fn sel(x0: i64, y0: i64, x1: i64, y1: i64) -> Sel {
        Sel { x0, y0, x1, y1 }
    }

    #[test]
    fn corners_in_any_order_make_one_selection() {
        assert_eq!(Sel::between((10, 20), (4, 2)), Some(sel(4, 2, 10, 20)));
        assert_eq!(Sel::between((3, 3), (3, 9)), None, "no width");
        let s = sel(4, 2, 10, 20);
        assert_eq!((s.width(), s.height()), (6, 18));
        assert_eq!(
            s.rect(),
            Some(PixelRect {
                x: 4,
                y: 2,
                width: 6,
                height: 18
            })
        );
    }

    #[test]
    fn moves_stay_on_the_monitor() {
        let s = sel(10, 10, 30, 20);
        assert_eq!(s.moved(5, -3, BOUNDS), sel(15, 7, 35, 17));
        assert_eq!(s.moved(-50, 0, BOUNDS), sel(0, 10, 20, 20));
        assert_eq!(s.moved(500, 500, BOUNDS), sel(80, 40, 100, 50));
    }

    #[test]
    fn handles_move_their_edges_and_cross_over() {
        let s = sel(10, 10, 30, 20);
        assert_eq!(s.resized(Grip::SouthEast, (40, 25)), sel(10, 10, 40, 25));
        assert_eq!(s.resized(Grip::West, (35, 0)), sel(30, 10, 35, 20));
        assert_eq!(s.resized(Grip::North, (0, 20)), s, "no pixels: unchanged");
        assert_eq!(s.resized(Grip::Move, (0, 0)), s);
    }

    #[test]
    fn a_press_grabs_a_handle_the_inside_or_nothing() {
        let r = Rect::from_min_max(pos2(100.0, 100.0), pos2(200.0, 160.0));
        assert_eq!(grip_at(Some(r), pos2(102.0, 99.0)), Some(Grip::NorthWest));
        assert_eq!(grip_at(Some(r), pos2(150.0, 161.0)), Some(Grip::South));
        assert_eq!(grip_at(Some(r), pos2(150.0, 130.0)), Some(Grip::Move));
        assert_eq!(grip_at(Some(r), pos2(50.0, 50.0)), None);
        assert_eq!(grip_at(None, pos2(150.0, 130.0)), None);
        // A small selection has no side handles; its corners still grab.
        let small = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
        assert_eq!(grip_at(Some(small), pos2(5.0, 0.0)), Some(Grip::NorthWest));
    }

    #[test]
    fn the_magnifier_flips_beside_the_pointer_near_edges() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let c = lens_center(screen, pos2(100.0, 100.0));
        assert!(c.x > 100.0 && c.y > 100.0);
        let c = lens_center(screen, pos2(790.0, 590.0));
        assert!(c.x < 790.0 && c.y < 590.0);
    }

    #[test]
    fn the_dim_covers_everything_but_the_selection() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let inner = Rect::from_min_max(pos2(20.0, 30.0), pos2(60.0, 70.0));
        let area: f32 = around(screen, inner).iter().map(|r| r.area()).sum();
        assert_eq!(area, 100.0 * 100.0 - 40.0 * 40.0);
    }
}
