//! The ruler's right-click menu (docs/ux-guidelines.md §7 Ruler): the orientation radios, the
//! Background / Opacity / Length submenus, Blur Background, Keep on Top…, Lock Position, Show
//! Cursor Readout, Settings… and Close. Every item runs a `ruler.*` command; Settings… opens [`settings`].
//!
//! The ruler window is only 40 px thick and an egui popup cannot leave its window, so the menu
//! gets a window of its own: an undecorated, transparent immediate viewport ([`viewport_id`])
//! big enough for the menu and one submenu beside it. Inside it the menu is the ui-kit popover,
//! opened at its top left, so it looks and behaves like every other Shade menu (hover and arrow
//! keys open submenus, Esc closes). It closes when an item fires, on a click outside the menu,
//! on Esc, on a click on the ruler, and when its window loses focus. Where the platform reports window positions the
//! window opens at the pointer; GNOME Wayland places it itself.
//!
//! "Keep on Top…" runs `ruler.keep_on_top`, which asks for the compositor's window menu; on
//! GNOME the app answers with a toast naming Alt+Space ([`super::WINDOW_MENU_HINT`]), and the
//! item's tooltip says so before it is clicked ([`KEEP_ON_TOP_NOTE`]).

use egui::{
    Id, Pos2, Rect, Response, Sense, TextStyle, Ui, Vec2, ViewportBuilder, ViewportClass,
    ViewportId, WindowLevel,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_engine::ruler::Preset;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::menu::{self as kit_menu, Menu};
use shade_ui_kit::widgets::swatch::Swatch;
use shade_ui_kit::widgets::{Button, Icon};

use super::settings;
use crate::app::{APP_ID, hex_color};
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

/// The menu window's viewport.
pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("shade-ruler-menu")
}

/// The width of the menu itself, in points (the mockup's 280).
pub fn menu_width(tokens: &Tokens) -> f32 {
    70.0 * tokens.spacing.grid
}

/// The room left around the menu for its shadow, in points.
pub fn margin(tokens: &Tokens) -> f32 {
    4.0 * tokens.spacing.grid
}

/// The menu window's size: the menu, a submenu beside it and the shadow margins.
pub fn window_size(tokens: &Tokens) -> Vec2 {
    let g = tokens.spacing.grid;
    Vec2::new(menu_width(tokens) * 2.0 + 2.0 * margin(tokens), 110.0 * g)
}

/// What the menu remembers between frames, in the egui memory of the app.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct State {
    /// The menu window is open.
    open: bool,
    /// It opened this frame, so its popover still has to be opened.
    fresh: bool,
    /// Where it was asked for, in screen points when the platform knows the ruler's position.
    at: Option<Pos2>,
    /// The ruler pass it was last drawn in, so it is drawn once per frame.
    drawn: Option<u64>,
    /// Its window has had the focus, so losing it closes the menu.
    focused: bool,
}

fn state_id() -> Id {
    Id::unique("shade-ruler-menu-state")
}

/// Opens the menu on a secondary click on `response` (a part of the ruler) and draws its window
/// while open. The ruler calls it for each of its parts; the window is drawn once a frame.
pub fn show(response: &Response, cx: &mut Cx) {
    let ctx = response.ctx.clone();
    // The root viewport's count: it runs every frame, while the ruler's own count stops when
    // the ruler hides and starts again from zero when it comes back.
    let pass = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    let mut state = ctx.data(|d| d.get_temp::<State>(state_id()).unwrap_or_default());
    // The ruler was hidden while the menu was open: it does not come back with it.
    if state.open && state.drawn.is_some_and(|p| p + 1 < pass || p > pass) {
        state = State::default();
    }
    // A primary click or drag on the ruler dismisses the menu, even if its window never got
    // the focus to lose.
    if state.open && (response.clicked() || response.drag_started()) {
        state = State::default();
    }
    if response.secondary_clicked() {
        let pointer = response.interact_pointer_pos();
        let origin = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min));
        state = State {
            open: true,
            fresh: true,
            at: pointer.zip(origin).map(|(p, o)| o + p.to_vec2()),
            drawn: None,
            focused: false,
        };
    }
    if state.open && state.drawn != Some(pass) {
        state.drawn = Some(pass);
        window(&ctx, &mut state, cx);
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// The menu window for one frame.
fn window(ctx: &egui::Context, state: &mut State, cx: &mut Cx) {
    let tokens = cx.tokens;
    let mut builder = ViewportBuilder::default()
        .with_title("Ruler menu")
        .with_app_id(APP_ID)
        .with_inner_size(window_size(&tokens))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_window_level(WindowLevel::AlwaysOnTop);
    if let Some(at) = state.at {
        let m = margin(&tokens);
        builder = builder.with_position(at - Vec2::splat(m));
    }
    let fresh = state.fresh;
    if fresh {
        ctx.send_viewport_cmd_to(viewport_id(), egui::ViewportCommand::Focus);
    }
    let (open, focused) = ctx.show_viewport_immediate(viewport_id(), builder, |ui, class| {
        let open = body(ui, cx, fresh);
        let (focused, close) = ui
            .ctx()
            .input(|i| (i.viewport().focused, i.viewport().close_requested()));
        let embedded = class == ViewportClass::EmbeddedWindow;
        // A close from the compositor (Alt+F4) dismisses the menu, not the ruler.
        (open && !close, if embedded { None } else { focused })
    });
    state.fresh = false;
    match focused {
        Some(true) => state.focused = true,
        Some(false) if state.focused => state.open = false,
        _ => {}
    }
    if !open {
        state.open = false;
    }
    if !state.open {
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
        settings::show(menu.ui(), cx);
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
        settings::show(ui, cx);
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
