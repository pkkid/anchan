//! The ruler window (docs/ux-guidelines.md §3, §7 Ruler): undecorated and translucent, its only
//! chrome is its right-click menu ([`menu`]) and the settings dialog ([`settings`]).
//!
//! The app opens it as its own viewport from [`viewport`] (no decorations, a transparent
//! surface, sized from the `ruler.*` settings) for `ruler.show` / `app.open { tool: "ruler" }`
//! and calls [`show`] with the window's whole area every frame. Its keys resolve in the `ruler`
//! context (Esc runs `ruler.hide`, which closes it).
//!
//! The window moves and resizes through the compositor (docs/product.md §4): a primary drag on
//! the body moves it and a drag on an end resizes it, both through [`crate::grab`], which holds
//! a move until the window has the focus. Only a resize drag on an end saves the new length to
//! `ruler.length` (one `coalesce` key per drag), and while it runs the app never asks for a
//! size ([`size_sync`]). While `ruler.lock` is on (L) both are refused. A middle-click runs
//! `ruler.rotate` (as R does), right-click opens [`menu`] at the pointer, double-click
//! [`settings::show`]. [`draw`] paints the ticks, numbers and cursor readout, and [`blur`] has
//! the ruler's shape for the background blur and the note its switch shows.
//!
//! The ruler owns its window's size: the app opens the window at the settings' size and
//! [`size_sync`] keeps it in step from then on (the viewport builder's size does not follow
//! the settings, or eframe would send it again with every saved length, fighting a drag).

pub mod blur;
pub mod draw;
pub mod menu;
pub mod settings;

use egui::{
    Color32, CursorIcon, Id, PointerButton, Rect, ResizeDirection, Response, Role, Sense, Ui, Vec2,
    ViewportBuilder, ViewportCommand, WidgetInfo,
};
use serde_json::{Value, json};
use shade_engine::Session;

use crate::dispatch::Cx;
use crate::grab;

/// The window's size in points before the settings are read (the `ruler.*` defaults).
pub const SIZE: Vec2 = Vec2::new(600.0, 40.0);

/// How far from each end, in points, a drag resizes instead of moving.
pub const END: f32 = 12.0;

/// The smallest ruler, in px: the `ruler.length` and `ruler.thickness` minimum.
pub const MIN_PX: f32 = 16.0;

/// The longest ruler, in px: the `ruler.length` maximum.
pub const MAX_PX: f32 = 16384.0;

/// The clear color behind every Shade window. It shows through the ruler's translucent surface
/// and the rounded corners of the main window and the mini picker.
pub const CLEAR: Color32 = Color32::TRANSPARENT;

/// The toast `ruler.keep_on_top` shows. eframe has no command for the compositor's window menu
/// and does not hand out a child viewport's winit window, so on GNOME the ruler explains the
/// shortcut that opens it instead (docs/ux-guidelines.md §7: never fail silently).
pub const WINDOW_MENU_HINT: &str = "Press Alt+Space on the ruler, then choose Always on Top";

/// The accessible labels of the ruler's parts (and what the harness tests find).
pub const BODY_LABEL: &str = "Ruler body";
/// The start end: left when horizontal, top when vertical.
pub const START_LABEL: &str = "Ruler start";
/// The far end: right when horizontal, bottom when vertical.
pub const END_LABEL: &str = "Ruler end";

/// The ruler's shape, from its settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// Horizontal (`ruler.orientation`), else vertical.
    pub horizontal: bool,
    /// `ruler.length`, in px.
    pub length: f32,
    /// `ruler.thickness`, in px.
    pub thickness: f32,
}

impl Default for Geometry {
    fn default() -> Geometry {
        Geometry {
            horizontal: true,
            length: SIZE.x,
            thickness: SIZE.y,
        }
    }
}

impl Geometry {
    /// Reads the `ruler.*` settings; a setting that cannot be read keeps its default.
    pub fn read(session: &Session) -> Geometry {
        let settings = session.settings();
        let get = |key: &str| settings.get(key).unwrap_or(Value::Null);
        let base = Geometry::default();
        let px = |v: Value, or: f32| v.as_f64().map_or(or, |n| n as f32);
        Geometry {
            horizontal: get("ruler.orientation").as_str() != Some("vertical"),
            length: px(get("ruler.length"), base.length),
            thickness: px(get("ruler.thickness"), base.thickness),
        }
    }

    /// The window size in points at `ppp` pixels per point.
    pub fn size(&self, ppp: f32) -> Vec2 {
        let ppp = if ppp > 0.0 { ppp } else { 1.0 };
        let (w, h) = if self.horizontal {
            (self.length, self.thickness)
        } else {
            (self.thickness, self.length)
        };
        Vec2::new(w, h) / ppp
    }

    /// The length in px of a window `size` points big at `ppp`.
    pub fn length_of(&self, size: Vec2, ppp: f32) -> f32 {
        let along = if self.horizontal { size.x } else { size.y };
        (along * ppp).round()
    }
}

/// The ruler viewport: undecorated, transparent, resizable, sized from the settings.
pub fn viewport(session: &Session, app_id: &str) -> ViewportBuilder {
    let size = Geometry::read(session).size(1.0);
    ViewportBuilder::default()
        .with_title("Ruler")
        .with_app_id(app_id)
        .with_inner_size(size)
        .with_min_inner_size(Vec2::splat(MIN_PX))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
}

/// What a ruler drag asks the compositor for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// Move the window.
    Move,
    /// Resize from the start end.
    Start,
    /// Resize from the far end.
    End,
}

impl Grab {
    /// The compositor grab for this part of a ruler that is `horizontal`.
    pub fn kind(self, horizontal: bool) -> grab::Kind {
        let dir = match (self, horizontal) {
            (Grab::Move, _) => return grab::Kind::Move,
            (Grab::Start, true) => ResizeDirection::West,
            (Grab::End, true) => ResizeDirection::East,
            (Grab::Start, false) => ResizeDirection::North,
            (Grab::End, false) => ResizeDirection::South,
        };
        grab::Kind::Resize(dir)
    }

    /// The viewport command for this grab on a ruler that is `horizontal`.
    pub fn command(self, horizontal: bool) -> ViewportCommand {
        self.kind(horizontal).command()
    }
}

/// What to do about the window size this frame (see [`size_sync`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeSync {
    /// Nothing changed.
    Keep,
    /// A resize drag on an end changed the window: save this length (px).
    Save(f32),
    /// The window differs from what the ruler needs (a rotate, a new length, the open menu):
    /// resize it to this (points).
    Resize(Vec2),
}

/// What [`size_sync`] remembers between frames.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SizeState {
    /// The window size last frame, in points.
    pub last: Option<Vec2>,
    /// The size last asked for with [`SizeSync::Resize`], so a compositor that keeps it
    /// smaller is not asked again every frame.
    pub asked: Option<Vec2>,
    /// A resize drag on an end is running: the settings it expects, from its start and then
    /// each length it saved. While it runs the app never asks for a size, and only its
    /// changes are saved.
    pub drag: Option<Geometry>,
    /// Counts the resize drags, so each one is its own `coalesce` key.
    pub drags: u64,
}

impl SizeState {
    /// A resize drag on an end began over the settings `geometry`: a new `coalesce` key.
    pub fn resize_started(&mut self, geometry: Geometry) {
        self.drags += 1;
        self.drag = Some(geometry);
        self.asked = None;
    }
}

/// One frame's view of the ruler window for [`size_sync`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeFrame {
    /// The window's size, in points.
    pub actual: Vec2,
    /// Pixels per point.
    pub ppp: f32,
    /// The least size the window needs besides the ruler, in points (the open menu,
    /// [`menu::room`]); zero for none.
    pub room: Vec2,
    /// The compositor is running a resize drag on one of the ruler's ends ([`crate::grab`]).
    pub resizing: bool,
}

/// How far apart two sizes in points may be and still count as one: less than a logical
/// pixel, so a length in px that a fractional scale cannot show exactly is not asked for again
/// and again.
const SLACK: f32 = 1.0;

/// Compares the window's size with what `state` saw last frame and what the ruler needs.
///
/// While a resize drag on an end runs, the compositor owns the size: each change is saved as
/// the new length and nothing is ever asked, so the app cannot fight the drag. The drag ends a
/// frame after the compositor lets go with no change left to save, or at once when something
/// else changed the settings. Any other change (a resize the app asked for, one answered late
/// or out of order, the compositor's own) is never saved: the window is asked again for the
/// size the settings want, once per new size.
pub fn size_sync(geometry: &Geometry, state: &mut SizeState, frame: SizeFrame) -> SizeSync {
    let same = |a: Vec2, b: Vec2| (a - b).abs().max_elem() < 0.5;
    let fits = |a: Vec2, b: Vec2| (a - b).abs().max_elem() < SLACK;
    let actual = frame.actual;
    let changed = state.last.is_some_and(|last| !same(last, actual));
    state.last = Some(actual);
    if state.drag.is_some_and(|d| d != *geometry) {
        // A rotate or a new length from elsewhere: the drag is over.
        state.drag = None;
    }
    if let Some(drag) = state.drag.as_mut() {
        if changed {
            let length = geometry.length_of(actual, frame.ppp).clamp(MIN_PX, MAX_PX);
            if (length - geometry.length).abs() >= 1.0 {
                drag.length = length;
                return SizeSync::Save(length);
            }
            return SizeSync::Keep;
        }
        if frame.resizing {
            return SizeSync::Keep;
        }
        state.drag = None;
    }
    let want = geometry.size(frame.ppp).max(frame.room);
    if fits(want, actual) {
        state.asked = None;
        return SizeSync::Keep;
    }
    if changed {
        // The window changed on its own, or answered only part of the way: ask again.
        state.asked = None;
    }
    if state.asked.is_some_and(|asked| same(asked, want)) {
        return SizeSync::Keep;
    }
    state.asked = Some(want);
    SizeSync::Resize(want)
}

fn size_id() -> Id {
    Id::unique("shade-ruler-size")
}

fn grab_id() -> Id {
    Id::unique("shade-ruler-grab")
}

fn rect_id() -> Id {
    Id::unique("shade-ruler-rect")
}

/// Forgets the window size the ruler saw last, so the size of the window it lands in is
/// answered with its own. Call it when the ruler moves to another window: the root viewport
/// took it over or gave it back, and that window still has its old size for a frame or two.
pub fn forget_size(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<SizeState>(size_id());
        *state = SizeState {
            drags: state.drags,
            ..SizeState::default()
        };
    });
}

/// Whether the compositor is moving the ruler window ([`crate::grab`]).
pub fn moving(ctx: &egui::Context) -> bool {
    grab::active(ctx, grab_id()) == Some(grab::Kind::Move)
}

/// The rect the ruler was last drawn over, in its window. It is smaller than the window while
/// the menu is open.
pub fn drawn_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Rect>(rect_id()))
}

/// Draws the ruler over `rect` and handles its pointer input.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx) {
    // An embedded viewport (the headless harness) is not a window the compositor resizes.
    let managed = !ui.ctx().embed_viewports();
    show_in(ui, rect, cx, managed);
}

/// [`show`], saying whether `rect` is a window the compositor sizes (`managed`): only then is
/// a resize drag saved from its size, and the window resized to the settings. Tests pass
/// `true` with a `rect` they resize themselves, standing in for the compositor.
pub fn show_in(ui: &mut Ui, rect: Rect, cx: &mut Cx, managed: bool) {
    let geometry = Geometry::read(cx.session());
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let size_id = size_id();
    let mut size = ctx.data(|d| d.get_temp::<SizeState>(size_id).unwrap_or_default());
    let resizing = matches!(grab::active(&ctx, grab_id()), Some(grab::Kind::Resize(_)));
    if managed {
        let frame = SizeFrame {
            actual: rect.size(),
            ppp,
            room: menu::room(&ctx, &cx.tokens).unwrap_or(Vec2::ZERO),
            resizing,
        };
        sync_size(&ctx, &geometry, &mut size, frame, cx);
    }
    // The ruler keeps its own size in the top left corner of a window that is bigger (the
    // menu is open, or a resize has not been answered yet). During a resize drag the window
    // leads and the settings follow a frame later, so the ruler fills it.
    let window = rect;
    let rect = if managed && size.drag.is_none() {
        Rect::from_min_size(rect.min, rect.size().min(geometry.size(ppp)))
    } else {
        rect
    };
    ctx.data_mut(|d| d.insert_temp(rect_id(), rect));

    let body = part(ui, rect, "body", BODY_LABEL);
    let (start, end) = ends(rect, geometry.horizontal);
    let resize_icon = if geometry.horizontal {
        CursorIcon::ResizeHorizontal
    } else {
        CursorIcon::ResizeVertical
    };
    let start = part(ui, start, "start", START_LABEL).on_hover_cursor(resize_icon);
    let end = part(ui, end, "end", END_LABEL).on_hover_cursor(resize_icon);

    let locked = cx
        .session()
        .settings()
        .get("ruler.lock")
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let grab = if locked {
        None
    } else if start.drag_started_by(PointerButton::Primary) {
        Some(Grab::Start)
    } else if end.drag_started_by(PointerButton::Primary) {
        Some(Grab::End)
    } else if body.drag_started_by(PointerButton::Primary) {
        Some(Grab::Move)
    } else {
        None
    };
    if grab.is_some_and(|g| g != Grab::Move) {
        size.resize_started(geometry);
    }
    grab::drive(&ctx, grab_id(), grab.map(|g| g.kind(geometry.horizontal)));
    ctx.data_mut(|d| d.insert_temp(size_id, size));

    let parts = [&body, &start, &end];
    let pointer = parts.iter().find_map(|r| r.hover_pos());
    let style = settings::preview(ui.ctx(), draw::Style::read(cx.session(), &cx.tokens));
    draw::paint(ui.painter(), rect, &style, pointer, &cx.tokens);

    let any = |f: fn(&Response) -> bool| parts.into_iter().any(f);
    if any(|r| r.clicked_by(PointerButton::Middle)) {
        let _ = cx.run("ruler.rotate", json!({}));
    }
    if any(|r| r.double_clicked()) {
        settings::show(ui, cx);
    }
    for response in parts {
        menu::open_on(response, rect.min);
    }
    menu::show(ui, window, cx, managed);
    settings::window(ui, cx);
}

/// Saves a resize drag to `ruler.length`, or resizes the window to what the ruler needs.
/// The size is the window's drawable size: Wayland gives no window position, so egui's
/// `inner_rect` stays empty there.
fn sync_size(
    ctx: &egui::Context,
    geometry: &Geometry,
    state: &mut SizeState,
    frame: SizeFrame,
    cx: &mut Cx,
) {
    match size_sync(geometry, state, frame) {
        SizeSync::Keep => {}
        SizeSync::Save(px) => {
            let coalesce = format!("ruler-resize-{}", state.drags);
            let _ = cx.run(
                "ruler.length.set",
                json!({ "px": px as i64, "coalesce": coalesce }),
            );
        }
        SizeSync::Resize(size) => ctx.send_viewport_cmd(ViewportCommand::InnerSize(size)),
    }
}

/// The start and far end grab areas of a ruler over `rect`.
fn ends(rect: Rect, horizontal: bool) -> (Rect, Rect) {
    if horizontal {
        let end = END.min(rect.width() / 3.0);
        (
            Rect::from_min_max(rect.min, egui::pos2(rect.min.x + end, rect.max.y)),
            Rect::from_min_max(egui::pos2(rect.max.x - end, rect.min.y), rect.max),
        )
    } else {
        let end = END.min(rect.height() / 3.0);
        (
            Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + end)),
            Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - end), rect.max),
        )
    }
}

/// An interactive part of the ruler, labelled for assistive tech.
fn part(ui: &mut Ui, rect: Rect, salt: &str, label: &'static str) -> Response {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("ruler", salt)),
        Sense::click_and_drag(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Group, true, label));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grabs_map_to_compositor_commands() {
        assert_eq!(Grab::Move.command(true), ViewportCommand::StartDrag);
        assert_eq!(
            Grab::Start.command(true),
            ViewportCommand::BeginResize(ResizeDirection::West)
        );
        assert_eq!(
            Grab::End.command(true),
            ViewportCommand::BeginResize(ResizeDirection::East)
        );
        assert_eq!(
            Grab::Start.command(false),
            ViewportCommand::BeginResize(ResizeDirection::North)
        );
        assert_eq!(
            Grab::End.command(false),
            ViewportCommand::BeginResize(ResizeDirection::South)
        );
    }

    #[test]
    fn geometry_sizes_follow_orientation_and_scale() {
        let g = Geometry::default();
        assert_eq!(g.size(1.0), Vec2::new(600.0, 40.0));
        assert_eq!(g.size(2.0), Vec2::new(300.0, 20.0));
        assert_eq!(
            g.size(0.0),
            Vec2::new(600.0, 40.0),
            "a bad scale counts as 1"
        );
        let v = Geometry {
            horizontal: false,
            ..g
        };
        assert_eq!(v.size(1.0), Vec2::new(40.0, 600.0));
        assert_eq!(v.length_of(Vec2::new(40.0, 351.4), 2.0), 703.0);
    }

    /// One frame of a window `actual` points big at 1 px per point, with no menu open.
    fn at(actual: Vec2) -> SizeFrame {
        SizeFrame {
            actual,
            ppp: 1.0,
            room: Vec2::ZERO,
            resizing: false,
        }
    }

    /// [`at`] while the compositor runs a resize drag.
    fn dragging(actual: Vec2) -> SizeFrame {
        SizeFrame {
            resizing: true,
            ..at(actual)
        }
    }

    #[test]
    fn a_ruler_that_changes_windows_forgets_the_size_it_saw() {
        let ctx = egui::Context::default();
        let seen = SizeState {
            last: Some(Vec2::new(600.0, 40.0)),
            asked: Some(Vec2::new(600.0, 40.0)),
            drag: Some(Geometry::default()),
            drags: 3,
        };
        ctx.data_mut(|d| d.insert_temp(size_id(), seen));
        forget_size(&ctx);
        let state = ctx.data(|d| d.get_temp::<SizeState>(size_id())).unwrap();
        assert_eq!(state.drags, 3, "drag keys stay distinct");
        assert_eq!(state.drag, None);
        // The editor-sized window the ruler lands in first is not a resize drag: it is asked
        // to take the ruler's size.
        let mut state = state;
        assert_eq!(state.last, None);
        let g = Geometry::default();
        assert_eq!(
            size_sync(&g, &mut state, at(Vec2::new(1280.0, 800.0))),
            SizeSync::Resize(Vec2::new(600.0, 40.0))
        );
    }

    #[test]
    fn a_resize_drag_saves_each_change_and_ends_when_the_compositor_lets_go() {
        let g = Geometry::default();
        let fits = Vec2::new(600.0, 40.0);
        let mut state = SizeState::default();
        assert_eq!(size_sync(&g, &mut state, at(fits)), SizeSync::Keep);
        state.resize_started(g);
        assert_eq!(state.drags, 1);
        assert_eq!(size_sync(&g, &mut state, dragging(fits)), SizeSync::Keep);
        let longer = Vec2::new(720.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, dragging(longer)),
            SizeSync::Save(720.0)
        );
        let saved = Geometry { length: 720.0, ..g };
        assert_eq!(
            size_sync(&saved, &mut state, dragging(longer)),
            SizeSync::Keep
        );
        // A resize that only changed the thickness saves nothing.
        let thicker = Vec2::new(720.0, 60.0);
        assert_eq!(
            size_sync(&saved, &mut state, dragging(thicker)),
            SizeSync::Keep
        );
        // Let go: the last change of the drag still counts, then the drag is over and the
        // thickness follows the settings again.
        let last = Vec2::new(730.0, 60.0);
        assert_eq!(
            size_sync(&saved, &mut state, at(last)),
            SizeSync::Save(730.0)
        );
        let saved = Geometry { length: 730.0, ..g };
        assert_eq!(
            size_sync(&saved, &mut state, at(last)),
            SizeSync::Resize(Vec2::new(730.0, 40.0))
        );
        assert_eq!(state.drag, None);
    }

    #[test]
    fn an_oscillating_resize_drag_is_never_fought() {
        // The bug: during a drag the app asked for the size it had just saved, while the
        // compositor was already a few px further on, and the end flickered between the two.
        let g = Geometry::default();
        let mut state = SizeState::default();
        let mut settings = g;
        assert_eq!(
            size_sync(&settings, &mut state, at(Vec2::new(600.0, 40.0))),
            SizeSync::Keep
        );
        state.resize_started(settings);
        for (i, length) in [700.0, 705.0, 700.0, 705.0, 705.0, 700.0]
            .into_iter()
            .enumerate()
        {
            let out = size_sync(&settings, &mut state, dragging(Vec2::new(length, 40.0)));
            assert!(!matches!(out, SizeSync::Resize(_)), "frame {i}: {out:?}");
            if let SizeSync::Save(px) = out {
                settings.length = px;
            }
            // A frame where the settings lag behind the window asks for nothing either.
            let lagging = Geometry {
                length: 600.0,
                ..settings
            };
            let mut copy = state;
            copy.drag = Some(lagging);
            let out = size_sync(&lagging, &mut copy, dragging(Vec2::new(length, 40.0)));
            assert!(!matches!(out, SizeSync::Resize(_)), "frame {i}: {out:?}");
        }
        assert_eq!(settings.length, 700.0);
    }

    #[test]
    fn a_fractional_scale_does_not_ask_for_a_length_it_cannot_show() {
        // At 1.25, 601 px is 480.8 points; the compositor gives the window 481.
        let g = Geometry {
            length: 601.0,
            ..Geometry::default()
        };
        let mut state = SizeState::default();
        let frame = SizeFrame {
            ppp: 1.25,
            ..at(Vec2::new(481.0, 32.0))
        };
        assert_eq!(size_sync(&g, &mut state, frame), SizeSync::Keep);
        // At 2, 601 px is 300.5 points; the window is 301 (or 300).
        let frame = SizeFrame {
            ppp: 2.0,
            ..at(Vec2::new(301.0, 20.0))
        };
        let mut state = SizeState::default();
        assert_eq!(size_sync(&g, &mut state, frame), SizeSync::Keep);
        // A drag there saves what the window shows, which then fits.
        state.resize_started(g);
        let frame = SizeFrame {
            ppp: 2.0,
            ..dragging(Vec2::new(350.5, 20.0))
        };
        assert_eq!(size_sync(&g, &mut state, frame), SizeSync::Save(701.0));
        let saved = Geometry { length: 701.0, ..g };
        let frame = SizeFrame {
            ppp: 2.0,
            ..at(Vec2::new(350.5, 20.0))
        };
        assert_eq!(size_sync(&saved, &mut state, frame), SizeSync::Keep);
        assert_eq!(size_sync(&saved, &mut state, frame), SizeSync::Keep);
    }

    #[test]
    fn a_rotate_keeps_the_length_even_when_answers_come_out_of_order() {
        let g = Geometry {
            length: 720.0,
            ..Geometry::default()
        };
        let wide = Vec2::new(720.0, 40.0);
        let tall = Vec2::new(40.0, 720.0);
        let mut state = SizeState::default();
        assert_eq!(size_sync(&g, &mut state, at(wide)), SizeSync::Keep);
        let rotated = Geometry {
            horizontal: false,
            ..g
        };
        assert_eq!(
            size_sync(&rotated, &mut state, at(wide)),
            SizeSync::Resize(tall)
        );
        // The answer comes in two steps, then a stale configure puts the old size back. Nothing
        // is saved (the bug saved 40, the old thickness, as the new length) and the window is
        // asked again for the vertical size.
        let half = Vec2::new(40.0, 40.0);
        assert_eq!(
            size_sync(&rotated, &mut state, at(half)),
            SizeSync::Resize(tall)
        );
        assert_eq!(size_sync(&rotated, &mut state, at(tall)), SizeSync::Keep);
        assert_eq!(
            size_sync(&rotated, &mut state, at(wide)),
            SizeSync::Resize(tall)
        );
        assert_eq!(size_sync(&rotated, &mut state, at(tall)), SizeSync::Keep);
        assert_eq!(
            rotated.length_of(tall, 1.0),
            720.0,
            "same length, now vertical"
        );
        // A rotate in the middle of a drag ends the drag instead of saving the new shape.
        state.resize_started(rotated);
        let back = g;
        assert_eq!(
            size_sync(&back, &mut state, dragging(tall)),
            SizeSync::Resize(wide)
        );
        assert_eq!(state.drag, None);
        assert_eq!(
            size_sync(&back, &mut state, dragging(half)),
            SizeSync::Resize(wide)
        );
    }

    #[test]
    fn a_window_that_opened_at_the_wrong_scale_follows_without_saving() {
        // At 2x the 600 px ruler opens 600 points wide and is shrunk to 300.
        let g = Geometry::default();
        let mut state = SizeState::default();
        let frame = |actual| SizeFrame {
            ppp: 2.0,
            ..at(actual)
        };
        let opened = Vec2::new(600.0, 40.0);
        let half = Vec2::new(300.0, 20.0);
        assert_eq!(
            size_sync(&g, &mut state, frame(opened)),
            SizeSync::Resize(half)
        );
        assert_eq!(size_sync(&g, &mut state, frame(half)), SizeSync::Keep);
        assert_eq!(size_sync(&g, &mut state, frame(half)), SizeSync::Keep);
    }

    #[test]
    fn a_constrained_resize_is_not_saved_or_asked_again() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(size_sync(&g, &mut state, at(fits)), SizeSync::Keep);
        // The settings ask for a ruler longer than the screen; the compositor stops at 1920.
        let long = Geometry {
            length: 4000.0,
            ..g
        };
        let want = Vec2::new(4000.0, 40.0);
        assert_eq!(
            size_sync(&long, &mut state, at(fits)),
            SizeSync::Resize(want)
        );
        let screen = Vec2::new(1920.0, 40.0);
        // Its answer is a change, so it is asked once more; then left alone.
        assert_eq!(
            size_sync(&long, &mut state, at(screen)),
            SizeSync::Resize(want)
        );
        assert_eq!(
            size_sync(&long, &mut state, at(screen)),
            SizeSync::Keep,
            "no re-ask"
        );
        assert_eq!(
            size_sync(&long, &mut state, at(screen)),
            SizeSync::Keep,
            "no re-ask"
        );
        // A drag is the user's and is saved.
        state.resize_started(long);
        let dragged = Vec2::new(1500.0, 40.0);
        assert_eq!(
            size_sync(&long, &mut state, dragging(dragged)),
            SizeSync::Save(1500.0)
        );
    }

    #[test]
    fn a_change_outside_a_drag_is_never_saved() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(size_sync(&g, &mut state, at(fits)), SizeSync::Keep);
        let other = Vec2::new(900.0, 40.0);
        assert_eq!(size_sync(&g, &mut state, at(other)), SizeSync::Resize(fits));
        assert_eq!(size_sync(&g, &mut state, at(fits)), SizeSync::Keep);
    }

    #[test]
    fn the_open_menu_grows_the_window_and_closing_it_shrinks_it() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(size_sync(&g, &mut state, at(fits)), SizeSync::Keep);
        let menu = SizeFrame {
            room: Vec2::new(700.0, 460.0),
            ..at(fits)
        };
        let grown = Vec2::new(700.0, 460.0);
        assert_eq!(size_sync(&g, &mut state, menu), SizeSync::Resize(grown));
        let menu = SizeFrame {
            actual: grown,
            ..menu
        };
        assert_eq!(
            size_sync(&g, &mut state, menu),
            SizeSync::Keep,
            "never saved"
        );
        assert_eq!(size_sync(&g, &mut state, at(grown)), SizeSync::Resize(fits));
    }

    #[test]
    fn a_length_the_window_already_has_forgets_the_last_ask() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let screen = Vec2::new(1920.0, 40.0);
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, at(screen)),
            SizeSync::Resize(fits)
        );
        // The compositor keeps 1920, then the settings ask for exactly that.
        let at_screen = Geometry {
            length: 1920.0,
            ..g
        };
        assert_eq!(
            size_sync(&at_screen, &mut state, at(screen)),
            SizeSync::Keep
        );
        // Back to 600: asked again, though 600 was the last ask.
        assert_eq!(
            size_sync(&g, &mut state, at(screen)),
            SizeSync::Resize(fits)
        );
    }

    #[test]
    fn ends_sit_at_each_end_of_the_long_axis() {
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(600.0, 40.0));
        let (start, end) = ends(rect, true);
        assert_eq!(
            start,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(END, 40.0))
        );
        assert_eq!(end.max, rect.max);
        assert_eq!(end.width(), END);
        let tall = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(40.0, 600.0));
        let (start, end) = ends(tall, false);
        assert_eq!(start.height(), END);
        assert_eq!(end.min.y, 600.0 - END);
        // A tiny ruler keeps a middle to move it by.
        let tiny = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(18.0, 16.0));
        assert_eq!(ends(tiny, true).0.width(), 6.0);
    }
}
