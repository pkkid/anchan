//! The ruler's right-click menu (docs/ux-guidelines.md §7 Ruler): the orientation radios, the
//! Background / Opacity / Length submenus, Blur Background, Keep on Top…, Lock Position, Show
//! Cursor Readout, Settings… and Close. Every item runs a `ruler.*` command; Settings… opens [`settings`].
//!
//! The ruler window is only 40 px thick and an egui popup cannot leave its window, and on
//! Wayland a window cannot place itself: a menu in a window of its own opened wherever the
//! compositor put it, in the middle of the screen. So the menu is drawn in the ruler's own
//! window instead. While it is open the ruler asks for a window big enough for the menu and a
//! submenu beside it, measured from the pointer ([`room`]); the window grows right and down
//! from its top left corner, which stays put, so the ruler does not move and the menu opens at
//! the pointer. The ruler keeps its own size in the top left corner and the rest of the window
//! is transparent. Once the window has grown (or the compositor would not grow it), the menu is
//! the ui-kit popover at the pointer, so it looks and behaves like every other Anchan menu
//! (hover and arrow keys open submenus, Esc closes). It closes when an item fires, on a click
//! outside the menu (in the grown window, so that click does not reach the window below), on
//! Esc, on a click on the ruler, and when the ruler window loses the focus; the window then
//! shrinks back to the ruler.
//!
//! "Keep on Top…" runs `ruler.keep_on_top`, which asks for the compositor's window menu; on
//! GNOME the app answers with a toast naming Alt+Space ([`super::WINDOW_MENU_HINT`]), and the
//! item's tooltip says so before it is clicked ([`KEEP_ON_TOP_NOTE`]).

use anchan_core::Color;
use anchan_engine::ruler::Preset;
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::menu::{self as kit_menu, Menu};
use anchan_ui_kit::widgets::swatch::Swatch;
use anchan_ui_kit::widgets::{Button, Icon};
use egui::{Id, Pos2, Rect, Response, Sense, TextStyle, Ui, Vec2, ViewportId};
use serde_json::{Value, json};

use super::settings;
use crate::app::hex_color;
use crate::dispatch::Cx;

/// The "Horizontal" radio.
pub const HORIZONTAL: &str = "Horizontal";
/// The "Vertical" radio.
pub const VERTICAL: &str = "Vertical";
/// The Background submenu (and its heading).
pub const BACKGROUND: &str = "Background";
/// The Opacity submenu.
pub const OPACITY: &str = "Opacity";
/// The Length submenu.
pub const LENGTH: &str = "Length";
/// The "Blur Background" check. Its tooltip says when the blur cannot show ([`super::blur::note`]).
pub const BLUR: &str = "Blur Background";
/// The "Keep on Top…" item's label.
pub const KEEP_ON_TOP: &str = "Keep on Top…";
/// The inline note on "Keep on Top…" (its tooltip).
pub const KEEP_ON_TOP_NOTE: &str =
    "Opens GNOME's window menu, where Always on Top works (Alt+Space)";
/// The "Lock Position" check.
pub const LOCK: &str = "Lock Position";
/// The "Show Cursor Readout" check.
pub const READOUT: &str = "Show Cursor Readout";
/// The "Settings…" item.
pub const SETTINGS: &str = "Settings…";
/// The "Close" item's label.
pub const CLOSE: &str = "Close";
/// The "+" swatch in the Background submenu: custom colors live in the settings dialog.
pub const CUSTOM: &str = "Custom colors…";

/// The background opacities the Opacity submenu offers, in percent.
pub const OPACITIES: [i64; 5] = [100, 85, 75, 50, 25];
/// The lengths the Length submenu offers, in px.
pub const LENGTHS: [i64; 6] = [200, 400, 600, 800, 1000, 1200];

/// The menu's display names for the presets, in [`Preset::ALL`] order.
pub fn preset_name(preset: Preset) -> &'static str {
    match preset {
        Preset::Paper => "Paper",
        Preset::Ink => "Ink",
        Preset::Highlighter => "Highlighter",
        Preset::Glass => "Glass",
    }
}

/// The label a length or opacity item shows.
pub fn px_label(px: i64) -> String {
    format!("{px} px")
}

/// The label an opacity item shows.
pub fn percent_label(percent: i64) -> String {
    format!("{percent}%")
}

/// The width of the menu itself, in points (the mockup's 280).
pub fn menu_width(tokens: &Tokens) -> f32 {
    70.0 * tokens.spacing.grid
}

/// The room left around the menu for its shadow, in points.
pub fn margin(tokens: &Tokens) -> f32 {
    4.0 * tokens.spacing.grid
}

/// The area the menu draws in: the menu, a submenu beside it and the shadow margins.
pub fn window_size(tokens: &Tokens) -> Vec2 {
    let g = tokens.spacing.grid;
    Vec2::new(menu_width(tokens) * 2.0 + 2.0 * margin(tokens), 110.0 * g)
}

/// Where the menu's area starts, from the point it opens at: its top left corner sits at that
/// point, less the shadow margins ([`body`]).
fn inset(tokens: &Tokens) -> Vec2 {
    let m = margin(tokens);
    Vec2::new(m, m - tokens.spacing.grid)
}

/// How long to wait, in frames, for the window to grow before showing the menu anyway (a
/// compositor that keeps the window smaller, at a screen edge).
const PATIENCE: u32 = 8;

/// What the menu remembers between frames, in the egui memory of the app.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct State {
    /// The menu is open.
    open: bool,
    /// Its popover still has to be opened.
    fresh: bool,
    /// The point it opened at, from the ruler's top left corner, in points.
    at: Vec2,
    /// The ruler pass it was last drawn in, so it is drawn once per frame.
    drawn: Option<u64>,
    /// Frames waited for the window to grow.
    waited: u32,
    /// The ruler window has had the focus since the menu opened, so losing it closes the menu.
    focused: bool,
}

fn state_id() -> Id {
    Id::unique("anchan-ruler-menu-state")
}

fn state(ctx: &egui::Context) -> State {
    ctx.data(|d| d.get_temp::<State>(state_id()).unwrap_or_default())
}

/// Whether the menu is open. The ruler's keys wait while it is: Esc closes the menu, not the
/// ruler.
pub fn is_open(ctx: &egui::Context) -> bool {
    state(ctx).open
}

/// The size the ruler window needs while the menu is open, from the ruler's top left corner, in
/// points. `None` while it is closed.
pub fn room(ctx: &egui::Context, tokens: &Tokens) -> Option<Vec2> {
    let state = state(ctx);
    state
        .open
        .then(|| state.at + window_size(tokens) - inset(tokens))
}

/// Opens the menu on a secondary click on `response` (a part of the ruler drawn from `origin`,
/// its top left corner), and closes it on a primary click or drag there. The ruler calls it for
/// each of its parts, then [`show`] once.
pub fn open_on(response: &Response, origin: Pos2) {
    let ctx = &response.ctx;
    let mut state = state(ctx);
    // A primary click or drag on the ruler dismisses the menu.
    if state.open && (response.clicked() || response.drag_started()) {
        state = State::default();
    }
    if response.secondary_clicked() {
        let at = response
            .interact_pointer_pos()
            .map_or(Vec2::ZERO, |p| p - origin);
        state = State {
            open: true,
            fresh: true,
            at,
            ..State::default()
        };
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// Draws the open menu in the ruler window `ui`, which covers `window` with the ruler at its top
/// left corner. In a window the compositor sizes (`managed`) it waits for the window to have
/// grown to [`room`].
pub fn show(ui: &mut Ui, window: Rect, cx: &mut Cx, managed: bool) {
    let ctx = ui.ctx().clone();
    // The root viewport's count: it runs every frame, while the ruler's own count stops when
    // the ruler hides and starts again from zero when it comes back.
    let pass = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    let mut state = state(&ctx);
    // The ruler was hidden while the menu was open: it does not come back with it.
    if state.open && state.drawn.is_some_and(|p| p + 1 < pass || p > pass) {
        state = State::default();
    }
    if state.open && state.drawn != Some(pass) {
        state.drawn = Some(pass);
        draw(ui, window, &mut state, cx, managed);
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// The open menu for one frame.
fn draw(ui: &mut Ui, window: Rect, state: &mut State, cx: &mut Cx, managed: bool) {
    let tokens = cx.tokens;
    let ctx = ui.ctx().clone();
    match ctx.input(|i| i.viewport().focused) {
        Some(true) => state.focused = true,
        Some(false) if state.focused => {
            *state = State::default();
            return;
        }
        _ => {}
    }
    let area = Rect::from_min_size(window.min + state.at - inset(&tokens), window_size(&tokens));
    let grown = window.max.x + 0.5 >= area.max.x && window.max.y + 0.5 >= area.max.y;
    if managed && !grown && state.waited < PATIENCE {
        state.waited += 1;
        ctx.request_repaint();
        return;
    }
    let mut menu_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let open = body(&mut menu_ui, cx, state.fresh);
    state.fresh = false;
    if !open {
        *state = State::default();
    }
}

/// Draws the menu at the top left of `ui`, opening its popover when `fresh`. Returns whether
/// it is still open (an item fired, a click outside it or Esc closes it).
pub fn body(ui: &mut Ui, cx: &mut Cx, fresh: bool) -> bool {
    let tokens = cx.tokens;
    let m = margin(&tokens);
    let gap = tokens.spacing.grid;
    let min = ui.max_rect().min + Vec2::new(m, m - gap);
    let anchor = ui.allocate_rect(
        Rect::from_min_size(min, Vec2::new(menu_width(&tokens), 0.0)),
        Sense::hover(),
    );
    let popup = kit_menu::popover_id(&anchor);
    if fresh {
        egui::Popup::open_id(ui.ctx(), popup);
    }
    let shown = kit_menu::popover(&tokens, &anchor, |menu| items(menu, cx));
    shown.is_some() && egui::Popup::is_id_open(ui.ctx(), popup)
}

/// The ruler settings the menu shows.
struct Current {
    horizontal: bool,
    preset: String,
    opacity: i64,
    length: i64,
    lock: bool,
    readout: bool,
    blur: bool,
}

impl Current {
    fn read(cx: &Cx) -> Current {
        let settings = cx.session().settings();
        let get = |key: &str| settings.get(key).unwrap_or(Value::Null);
        Current {
            blur: get("ruler.blur").as_bool().unwrap_or(false),
            horizontal: get("ruler.orientation").as_str() != Some("vertical"),
            preset: get("ruler.preset").as_str().unwrap_or_default().to_string(),
            opacity: get("ruler.opacity").as_i64().unwrap_or(-1),
            length: get("ruler.length").as_i64().unwrap_or(-1),
            lock: get("ruler.lock").as_bool().unwrap_or(false),
            readout: get("ruler.readout").as_bool().unwrap_or(true),
        }
    }
}

fn items(menu: &mut Menu<'_, '_>, cx: &mut Cx) {
    let now = Current::read(cx);
    let width = menu_width(&cx.tokens) - 2.0 * kit_menu::metrics(&cx.tokens).padding;
    menu.ui().set_min_width(width);

    // R switches to whichever orientation is not on.
    let r = |on: bool| (!on).then_some("R");
    if menu
        .radio(HORIZONTAL, now.horizontal, r(now.horizontal))
        .clicked()
    {
        run(
            cx,
            "ruler.orientation.set",
            json!({ "value": "horizontal" }),
        );
    }
    if menu
        .radio(VERTICAL, !now.horizontal, r(!now.horizontal))
        .clicked()
    {
        run(cx, "ruler.orientation.set", json!({ "value": "vertical" }));
    }
    menu.separator();

    menu.submenu(BACKGROUND, |sub| background(sub, cx, &now.preset));
    menu.submenu(OPACITY, |sub| {
        for percent in OPACITIES {
            let label = percent_label(percent);
            if sub.radio(&label, now.opacity == percent, None).clicked() {
                run(cx, "ruler.style.set", json!({ "opacity": percent }));
            }
        }
    });
    menu.submenu(LENGTH, |sub| {
        for px in LENGTHS {
            let label = px_label(px);
            if sub.radio(&label, now.length == px, None).clicked() {
                run(cx, "ruler.length.set", json!({ "px": px }));
            }
        }
    });
    let mut blur = now.blur;
    let check = menu.check(BLUR, &mut blur, None);
    let check = match super::blur::note(cx.session()) {
        Some(note) => check.on_hover_text(note),
        None => check,
    };
    if check.clicked() {
        run(cx, "ruler.blur.set", json!({ "on": blur }));
    }
    menu.separator();

    if menu
        .item(KEEP_ON_TOP, None)
        .on_hover_text(KEEP_ON_TOP_NOTE)
        .clicked()
    {
        run(cx, "ruler.keep_on_top", json!({}));
    }
    let mut lock = now.lock;
    if menu.check(LOCK, &mut lock, Some("L")).clicked() {
        run(cx, "ruler.lock.set", json!({ "on": lock }));
    }
    let mut readout = now.readout;
    if menu.check(READOUT, &mut readout, None).clicked() {
        run(cx, "ruler.readout.set", json!({ "on": readout }));
    }
    menu.separator();

    if menu.item(SETTINGS, None).clicked() {
        settings::open(menu.ui().ctx());
    }
    if menu.item(CLOSE, Some("Esc")).clicked() {
        run(cx, "ruler.hide", json!({}));
    }
}

/// The Background submenu: a swatch per preset, then "+" for the settings dialog.
fn background(menu: &mut Menu<'_, '_>, cx: &mut Cx, current: &str) {
    let tokens = cx.tokens;
    let g = tokens.spacing.grid;
    menu.section(BACKGROUND);
    let ui = menu.ui();
    let mut chosen = None;
    let mut custom = false;
    let cell = 14.0 * g;
    let swatch = 10.0 * g;
    let mut cells: Vec<Option<Preset>> = Preset::ALL.into_iter().map(Some).collect();
    cells.push(None);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric((3.0 * g) as i8, (2.0 * g) as i8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0 * g, 2.0 * g);
            for row in cells.chunks(3) {
                ui.horizontal(|ui| {
                    for cell_preset in row {
                        ui.allocate_ui_with_layout(
                            Vec2::new(cell, cell + 4.0 * g),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = g;
                                match cell_preset {
                                    Some(preset) => {
                                        let style = preset.style();
                                        // The usual 85% reads as solid; only a see-through
                                        // preset (Glass) shows its checkerboard.
                                        let alpha = if style.opacity >= 85 {
                                            255
                                        } else {
                                            (style.opacity * 255 / 100).clamp(0, 255) as u8
                                        };
                                        let base = hex_color(style.background).unwrap_or_default();
                                        let color =
                                            Color::from_rgba8(base.r(), base.g(), base.b(), alpha);
                                        let name = preset_name(*preset);
                                        let out = Swatch::new(&tokens, color)
                                            .name(Some(name))
                                            .size(swatch)
                                            .selected(current == preset.id())
                                            .show(ui);
                                        if out.response.clicked() {
                                            chosen = Some(*preset);
                                        }
                                        // Painted, not a label: the swatch already
                                        // carries the name for assistive tech.
                                        let galley = ui.painter().layout_no_wrap(
                                            name.to_string(),
                                            TextStyle::Small.resolve(ui.style()),
                                            tokens.colors.fg_dim,
                                        );
                                        let (rect, _) =
                                            ui.allocate_exact_size(galley.size(), Sense::hover());
                                        ui.painter().galley(rect.min, galley, tokens.colors.fg_dim);
                                    }
                                    None => {
                                        let b = Button::icon(&tokens, Icon::Plus, CUSTOM)
                                            .raised()
                                            .min_width(swatch);
                                        if ui.add(b).clicked() {
                                            custom = true;
                                        }
                                    }
                                }
                            },
                        );
                    }
                });
            }
        });
    if let Some(preset) = chosen {
        run(cx, "ruler.preset.apply", json!({ "name": preset.id() }));
        ui.close();
    }
    if custom {
        settings::open(ui.ctx());
        ui.close();
    }
}

/// Runs a menu command. A failure is the dispatcher's to report (it toasts errors).
fn run(cx: &mut Cx, id: &str, params: Value) {
    let _ = cx.run(id, params);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_names() {
        assert_eq!(px_label(600), "600 px");
        assert_eq!(percent_label(85), "85%");
        let names: Vec<&str> = Preset::ALL.into_iter().map(preset_name).collect();
        assert_eq!(names, ["Paper", "Ink", "Highlighter", "Glass"]);
        assert!(OPACITIES.contains(&85), "the default opacity is offered");
        assert!(LENGTHS.contains(&600), "the default length is offered");
    }
}
