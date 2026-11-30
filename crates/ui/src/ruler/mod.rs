//! The ruler window (docs/ux-guidelines.md §3, §7 Ruler): undecorated and translucent, its only
//! chrome is its right-click menu ([`menu`]) and the settings dialog ([`settings`]).
//!
//! The app opens it as its own viewport from [`viewport`] (no decorations, a transparent
//! surface, sized from the `ruler.*` settings) for `ruler.show` / `app.open { tool: "ruler" }`
//! and calls [`show`] with the window's whole area every frame. Its keys resolve in the `ruler`
//! context (Esc runs `ruler.hide`, which closes it).
//!
//! The window moves and resizes through the compositor (docs/product.md §4): a primary drag on
//! the body sends [`ViewportCommand::StartDrag`], a drag on an end sends
//! [`ViewportCommand::BeginResize`], and the new length is saved back to `ruler.length` (one
//! `coalesce` key per drag). While `ruler.lock` is on (L) both are refused. A middle-click
//! runs `ruler.rotate` (as R does), right-click opens [`menu::show`], double-click
//! [`settings::show`]. [`draw`] paints the ticks, numbers and cursor readout, and [`blur`] has
//! the ruler's shape for the background blur and the note its switch shows.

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

/// The window's size in points before the settings are read (the `ruler.*` defaults).
pub const SIZE: Vec2 = Vec2::new(600.0, 40.0);

/// How far from each end, in points, a drag resizes instead of moving.
pub const END: f32 = 12.0;

/// The smallest ruler, in px: the `ruler.length` and `ruler.thickness` minimum.
pub const MIN_PX: f32 = 16.0;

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
    /// The viewport command for this grab on a ruler that is `horizontal`.
    pub fn command(self, horizontal: bool) -> ViewportCommand {
        let dir = match (self, horizontal) {
            (Grab::Move, _) => return ViewportCommand::StartDrag,
            (Grab::Start, true) => ResizeDirection::West,
            (Grab::End, true) => ResizeDirection::East,
            (Grab::Start, false) => ResizeDirection::North,
            (Grab::End, false) => ResizeDirection::South,
        };
        ViewportCommand::BeginResize(dir)
    }
}

/// What to do about the window size this frame (see [`size_sync`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeSync {
    /// Nothing changed.
    Keep,
    /// The compositor resized the window: save this length (px).
    Save(f32),
    /// The settings changed (a rotate, a new length): resize the window to this (points).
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
    /// A resize was asked for and the window has not changed since: the next change is the
    /// answer, not a drag.
    pub pending: bool,
    /// Counts the resize drags, so each one is its own `coalesce` key.
    pub drags: u64,
}

impl SizeState {
    /// An end drag began: a new `coalesce` key, and a resize the compositor never answered
    /// does not swallow this drag's change.
    pub fn resize_started(&mut self) {
        self.drags += 1;
        self.pending = false;
    }
}

/// Compares the window's `actual` size (points) with what `state` saw last frame and what
/// the settings want. A change the app did not ask for is the compositor's (a resize drag), so
/// its length is saved; otherwise a window that differs from the settings follows them, once
/// per new size.
pub fn size_sync(geometry: &Geometry, state: &mut SizeState, actual: Vec2, ppp: f32) -> SizeSync {
    let close = |a: Vec2, b: Vec2| (a - b).abs().max_elem() < 0.5;
    let want = geometry.size(ppp);
    let changed = state.last.is_some_and(|last| !close(last, actual));
    state.last = Some(actual);
    if changed {
        if state.pending {
            state.pending = false;
            return SizeSync::Keep;
        }
        state.asked = None;
        let length = geometry.length_of(actual, ppp);
        if (length - geometry.length).abs() >= 1.0 {
            return SizeSync::Save(length.max(MIN_PX));
        }
        return SizeSync::Keep;
    }
    if close(want, actual) {
        state.asked = None;
        return SizeSync::Keep;
    }
    if state.asked.is_some_and(|asked| close(asked, want)) {
        return SizeSync::Keep;
    }
    state.asked = Some(want);
    state.pending = true;
    SizeSync::Resize(want)
}

fn size_id() -> Id {
    Id::unique("shade-ruler-size")
}

/// Forgets the window size the ruler saw last, so the next one is not taken for a resize drag
/// and saved. Call it when the ruler moves to another window: the root viewport took it over
/// or gave it back, and that window still has its old size for a frame or two.
pub fn forget_size(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<SizeState>(size_id());
        *state = SizeState {
            drags: state.drags,
            ..SizeState::default()
        };
    });
}

/// Draws the ruler over `rect` and handles its pointer input.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx) {
    // An embedded viewport (the headless harness) is not a window the compositor resizes.
    let managed = !ui.ctx().embed_viewports();
    show_in(ui, rect, cx, managed);
}

/// [`show`], saying whether `rect` is a window the compositor sizes (`managed`): only then is
/// a change in its size a resize drag to save, and a settings change resized. Tests pass
/// `true` with a `rect` they resize themselves, standing in for the compositor.
pub fn show_in(ui: &mut Ui, rect: Rect, cx: &mut Cx, managed: bool) {
    let geometry = Geometry::read(cx.session());
    let ctx = ui.ctx().clone();
    let size_id = size_id();
    let mut size = ctx.data(|d| d.get_temp::<SizeState>(size_id).unwrap_or_default());
    if managed {
        sync_size(&ctx, &geometry, &mut size, rect.size(), cx);
    }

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
    if let Some(grab) = grab {
        if grab != Grab::Move {
            size.resize_started();
        }
        ctx.send_viewport_cmd(grab.command(geometry.horizontal));
    }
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
        menu::show(response, cx);
    }
    settings::window(ui, cx);
}

/// Saves a compositor resize to `ruler.length`, or resizes the window to the settings.
/// `actual` is the window's drawable size: Wayland gives no window position, so egui's
/// `inner_rect` stays empty there.
fn sync_size(
    ctx: &egui::Context,
    geometry: &Geometry,
    state: &mut SizeState,
    actual: Vec2,
    cx: &mut Cx,
) {
    match size_sync(geometry, state, actual, ctx.pixels_per_point()) {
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

    #[test]
    fn a_ruler_that_changes_windows_forgets_the_size_it_saw() {
        let ctx = egui::Context::default();
        let seen = SizeState {
            last: Some(Vec2::new(600.0, 40.0)),
            asked: Some(Vec2::new(600.0, 40.0)),
            pending: true,
            drags: 3,
        };
        ctx.data_mut(|d| d.insert_temp(size_id(), seen));
        forget_size(&ctx);
        let state = ctx.data(|d| d.get_temp::<SizeState>(size_id())).unwrap();
        assert_eq!(state.drags, 3, "drag keys stay distinct");
        // The editor-sized window the ruler lands in first is not a resize drag: it is asked
        // to take the ruler's size.
        let mut state = state;
        assert_eq!(state.last, None);
        let g = Geometry::default();
        assert_eq!(
            size_sync(&g, &mut state, Vec2::new(1280.0, 800.0), 1.0),
            SizeSync::Resize(Vec2::new(600.0, 40.0))
        );
    }

    #[test]
    fn size_sync_saves_compositor_resizes_and_follows_settings() {
        let g = Geometry::default();
        let fits = Vec2::new(600.0, 40.0);
        let mut state = SizeState::default();
        assert_eq!(size_sync(&g, &mut state, fits, 1.0), SizeSync::Keep);
        assert_eq!(size_sync(&g, &mut state, fits, 1.0), SizeSync::Keep);
        // The compositor made it longer: save the new length.
        let longer = Vec2::new(720.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, longer, 1.0),
            SizeSync::Save(720.0)
        );
        // Once saved, the window and the settings agree again.
        let saved = Geometry { length: 720.0, ..g };
        assert_eq!(size_sync(&saved, &mut state, longer, 1.0), SizeSync::Keep);
        // A resize that only changed the thickness saves nothing.
        let thicker = Vec2::new(720.0, 60.0);
        assert_eq!(size_sync(&saved, &mut state, thicker, 1.0), SizeSync::Keep);
        // A rotate changed the settings: the window follows.
        let rotated = Geometry {
            horizontal: false,
            ..saved
        };
        let tall = Vec2::new(40.0, 720.0);
        assert_eq!(
            size_sync(&rotated, &mut state, thicker, 1.0),
            SizeSync::Resize(tall)
        );
    }

    #[test]
    fn a_window_that_opened_at_the_wrong_scale_follows_without_saving() {
        // At 2x the 600 px ruler opens 600 points wide and is shrunk to 300.
        let g = Geometry::default();
        let mut state = SizeState::default();
        let opened = Vec2::new(600.0, 40.0);
        let half = Vec2::new(300.0, 20.0);
        assert_eq!(
            size_sync(&g, &mut state, opened, 2.0),
            SizeSync::Resize(half)
        );
        assert_eq!(size_sync(&g, &mut state, half, 2.0), SizeSync::Keep);
        assert_eq!(size_sync(&g, &mut state, half, 2.0), SizeSync::Keep);
    }

    #[test]
    fn a_constrained_resize_is_not_saved_or_asked_again() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(size_sync(&g, &mut state, fits, 1.0), SizeSync::Keep);
        // The settings ask for a ruler longer than the screen; the compositor stops at 1920.
        let long = Geometry {
            length: 4000.0,
            ..g
        };
        let want = Vec2::new(4000.0, 40.0);
        assert_eq!(
            size_sync(&long, &mut state, fits, 1.0),
            SizeSync::Resize(want)
        );
        let screen = Vec2::new(1920.0, 40.0);
        assert_eq!(
            size_sync(&long, &mut state, screen, 1.0),
            SizeSync::Keep,
            "no save"
        );
        assert_eq!(
            size_sync(&long, &mut state, screen, 1.0),
            SizeSync::Keep,
            "no re-ask"
        );
        // A later drag is the user's again and is saved.
        let dragged = Vec2::new(1500.0, 40.0);
        assert_eq!(
            size_sync(&long, &mut state, dragged, 1.0),
            SizeSync::Save(1500.0)
        );
        // And a new length after it is asked for even if it was asked before.
        assert_eq!(
            size_sync(&long, &mut state, dragged, 1.0),
            SizeSync::Resize(want)
        );
    }

    #[test]
    fn an_unanswered_resize_does_not_swallow_the_next_drag() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let screen = Vec2::new(1920.0, 40.0);
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, screen, 1.0),
            SizeSync::Resize(fits)
        );
        // The compositor leaves it at 1920; a drag then changes it once.
        assert_eq!(size_sync(&g, &mut state, screen, 1.0), SizeSync::Keep);
        state.resize_started();
        assert_eq!(state.drags, 1);
        let dragged = Vec2::new(1000.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, dragged, 1.0),
            SizeSync::Save(1000.0)
        );
    }

    #[test]
    fn a_length_the_window_already_has_forgets_the_last_ask() {
        let g = Geometry::default();
        let mut state = SizeState::default();
        let screen = Vec2::new(1920.0, 40.0);
        let fits = Vec2::new(600.0, 40.0);
        assert_eq!(
            size_sync(&g, &mut state, screen, 1.0),
            SizeSync::Resize(fits)
        );
        // The compositor keeps 1920, then the settings ask for exactly that.
        let at_screen = Geometry {
            length: 1920.0,
            ..g
        };
        assert_eq!(
            size_sync(&at_screen, &mut state, screen, 1.0),
            SizeSync::Keep
        );
        // Back to 600: asked again, though 600 was the last ask.
        assert_eq!(
            size_sync(&g, &mut state, screen, 1.0),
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
