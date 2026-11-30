//! The ruler's settings dialog (docs/ux-guidelines.md §7 Ruler, docs/product.md §4
//! Appearance), opened by a double-click on the ruler, or by Settings… or the "+" swatch in its
//! menu.
//!
//! It is the ui-kit preferences dialog: the four presets as cards, then the Appearance rows
//! (background and tick colors, background opacity, blur, thickness, font size), the Ruler rows
//! (orientation, length, lock, cursor readout) and, on GNOME, a note on Keep on Top and window
//! placement with the menu's Keep on Top… button. Every row reads the `ruler.*` settings
//! each frame and runs a `ruler.*` command when it changes, so the ruler previews each change
//! and it is saved at once (there is no Apply button). The color buttons offer the preset colors
//! and the active palette.
//!
//! An opacity drag is one save: while the slider is dragged the ruler is drawn with the dragged
//! opacity ([`preview`]) and `ruler.style.set` runs once, when the drag ends. A click on the
//! track or a key step saves at once.
//!
//! The ruler window is only 40 px thick and an egui dialog cannot leave its window, so, like the
//! menu ([`super::menu`]), the dialog gets a window of its own: an undecorated, transparent
//! immediate viewport ([`viewport_id`]) big enough for the dialog and its shadow. The ruler
//! draws it every frame through [`window`]. It closes on its close button, Esc, a close from
//! the compositor, and when the ruler hides.

use egui::{
    Color32, CornerRadius, Id, Rect, Response, Role, Sense, Stroke, StrokeKind, TextStyle, Ui,
    Vec2, ViewportBuilder, ViewportClass, ViewportId, WidgetInfo,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_engine::ruler::Preset;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::prefs;
use shade_ui_kit::widgets::swatch::SwatchItem;
use shade_ui_kit::widgets::{Button, Group, Number, PrefRow, PrefsDialog};

use super::draw;
use super::menu::preset_name;
use crate::app::{APP_ID, hex_color};
use crate::dispatch::Cx;
use crate::palette_tray;

/// The dialog's title.
pub const TITLE: &str = "Ruler Settings";
/// The presets group.
pub const PRESETS: &str = "Presets";
/// The appearance group.
pub const APPEARANCE: &str = "Appearance";
/// The background color row.
pub const BACKGROUND: &str = "Background";
/// The tick color row.
pub const TICKS: &str = "Ticks and numbers";
/// The background opacity row.
pub const OPACITY: &str = "Background opacity";
/// The blur row. Its subtitle says when the blur cannot show ([`super::blur::note`]).
pub const BLUR: &str = "Blur background";
/// The thickness row.
pub const THICKNESS: &str = "Thickness";
/// The font size row.
pub const FONT_SIZE: &str = "Font size";
/// The ruler group: its shape and behavior.
pub const RULER: &str = "Ruler";
/// The orientation row.
pub const ORIENTATION: &str = "Orientation";
/// The orientation choices, in `ruler.orientation` order.
pub const ORIENTATIONS: [&str; 2] = ["Horizontal", "Vertical"];
/// The length row.
pub const LENGTH: &str = "Length";
/// The lock row.
pub const LOCK: &str = "Lock position";
/// The cursor readout row.
pub const READOUT: &str = "Show cursor readout";
/// The window group, shown on GNOME.
pub const WINDOW: &str = "Window";
/// The note on what GNOME does not allow (the window group's description).
pub const GNOME_NOTE: &str = "GNOME does not let an app keep itself on top or choose where \
                              its window goes. Its window menu can keep the ruler on top.";
/// The keep on top row.
pub const KEEP_ON_TOP: &str = "Keep on top";
/// The keep on top row's subtitle.
pub const KEEP_ON_TOP_NOTE: &str = "Choose Always on Top in the window menu (Alt+Space)";
/// The keep on top row's button: the menu's item, running the same `ruler.keep_on_top`.
pub const KEEP_ON_TOP_BUTTON: &str = "Keep on Top…";

/// The opacity slider: whole percents.
pub fn opacity_number() -> Number {
    Number::new(0.0, 100.0).suffix("%")
}

/// The thickness entry: `ruler.thickness`, in px.
pub fn thickness_number() -> Number {
    Number::new(16.0, 256.0).suffix(" px")
}

/// The font size entry: `ruler.font_size`, in pt.
pub fn font_size_number() -> Number {
    Number::new(6.0, 48.0).suffix(" pt")
}

/// The length entry: `ruler.length`, in px.
pub fn length_number() -> Number {
    Number::new(16.0, 16384.0).step(10.0).suffix(" px")
}

/// The settings window's viewport.
pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("shade-ruler-settings")
}

/// The room left around the dialog for its shadow, in points.
pub fn margin(tokens: &Tokens) -> f32 {
    6.0 * tokens.spacing.grid
}

/// The settings window's size: the dialog (which scrolls past this) and its shadow margins.
pub fn window_size(tokens: &Tokens) -> Vec2 {
    let m = margin(tokens);
    Vec2::new(
        prefs::metrics(tokens).width + 2.0 * m,
        200.0 * tokens.spacing.grid,
    )
}

/// The `#RRGGBB` of a color; the ruler's opacity is its own setting.
pub fn hex(color: Color) -> String {
    let [r, g, b, _] = color.to_rgba8();
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// What the dialog remembers between frames, in the egui memory of the app.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct State {
    /// The dialog is open.
    open: bool,
    /// It opened this frame, so its window still has to be focused.
    fresh: bool,
    /// The ruler pass it was last drawn in, so it is drawn once per frame.
    drawn: Option<u64>,
    /// The opacity being dragged, in percent: the ruler shows it, and it is saved at the end.
    dragging: Option<i64>,
}

fn state_id() -> Id {
    Id::unique("shade-ruler-settings-state")
}

fn state(ctx: &egui::Context) -> State {
    ctx.data(|d| d.get_temp::<State>(state_id()).unwrap_or_default())
}

fn set_state(ctx: &egui::Context, state: State) {
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// Opens the settings dialog for the ruler window `ui` is in (or raises it when open).
pub fn show(ui: &mut Ui, _cx: &mut Cx) {
    open(ui.ctx());
}

/// Opens the dialog: the ruler draws it from the next [`window`] call.
pub fn open(ctx: &egui::Context) {
    // A fresh state: one left from an earlier dialog must not look like a hidden ruler.
    set_state(
        ctx,
        State {
            open: true,
            fresh: true,
            ..State::default()
        },
    );
}

/// Whether the dialog is open.
pub fn is_open(ctx: &egui::Context) -> bool {
    state(ctx).open
}

/// The ruler's `style` with the change being dragged in the dialog, if any.
pub fn preview(ctx: &egui::Context, mut style: draw::Style) -> draw::Style {
    if let Some(percent) = state(ctx).dragging {
        style.opacity = (percent as f32 / 100.0).clamp(0.0, 1.0);
    }
    style
}

/// Draws the settings window while the dialog is open. The ruler calls it every frame.
pub fn window(ui: &Ui, cx: &mut Cx) {
    let ctx = ui.ctx().clone();
    // The root viewport's count runs every frame; the ruler's stops while it is hidden.
    let pass = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    let mut s = state(&ctx);
    if !s.open {
        return;
    }
    // The ruler was hidden while the dialog was open: it does not come back with it.
    if s.drawn.is_some_and(|p| p + 1 < pass || p > pass) {
        set_state(&ctx, State::default());
        return;
    }
    if s.drawn == Some(pass) {
        return;
    }
    s.drawn = Some(pass);
    let fresh = s.fresh;
    s.fresh = false;
    set_state(&ctx, s);

    let tokens = cx.tokens;
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id(APP_ID)
        .with_inner_size(window_size(&tokens))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false);
    if fresh {
        ctx.send_viewport_cmd_to(viewport_id(), egui::ViewportCommand::Focus);
    }
    let open = ctx.show_viewport_immediate(viewport_id(), builder, |ui, class| {
        let open = body(ui, cx);
        let close = ui.ctx().input(|i| i.viewport().close_requested());
        // A close from the compositor (Alt+F4) closes the dialog, not the ruler.
        let embedded = class == ViewportClass::EmbeddedWindow;
        open && (embedded || !close)
    });
    if !open {
        close(&ctx);
    }
}

/// Closes the dialog. A drag in progress is dropped unsaved.
pub fn close(ctx: &egui::Context) {
    set_state(ctx, State::default());
}

/// Draws the dialog centered in `ui`'s window. Returns whether it is still open (the close
/// button and Esc close it).
pub fn body(ui: &mut Ui, cx: &mut Cx) -> bool {
    // The window is the dialog's own, so nothing behind it is dimmed.
    let mut tokens = cx.tokens;
    tokens.colors.shadow = Color32::TRANSPARENT;
    let ctx = ui.ctx().clone();
    // The window's height less the shadow margins and the header: the content scrolls past it.
    let m = margin(&tokens);
    let max_h = (ctx.content_rect().height() - 2.0 * m - prefs::metrics(&tokens).header).max(0.0);
    let dialog = PrefsDialog::new("shade-ruler-settings", TITLE).max_height(max_h);
    let mut page = 0;
    let out = dialog.show(&tokens, &ctx, &mut page, |ui, _| content(ui, cx));
    !out.close
}

/// The ruler settings the dialog shows.
struct Current {
    preset: String,
    background: Color,
    foreground: Color,
    opacity: f64,
    thickness: f64,
    font_size: f64,
    horizontal: bool,
    length: f64,
    lock: bool,
    readout: bool,
    blur: bool,
}

impl Current {
    fn read(cx: &Cx) -> Current {
        let settings = cx.session().settings();
        let get = |key: &str| settings.get(key).unwrap_or(Value::Null);
        let color = |key: &str, or: Color32| {
            let c = get(key).as_str().and_then(hex_color).unwrap_or(or);
            Color::from_rgba8(c.r(), c.g(), c.b(), 255)
        };
        let num = |key: &str, or: f64| get(key).as_f64().unwrap_or(or);
        Current {
            preset: get("ruler.preset").as_str().unwrap_or_default().to_string(),
            background: color("ruler.background", Color32::WHITE),
            foreground: color("ruler.foreground", Color32::BLACK),
            opacity: num("ruler.opacity", 85.0),
            thickness: num("ruler.thickness", 40.0),
            font_size: num("ruler.font_size", 11.0),
            horizontal: get("ruler.orientation").as_str() != Some("vertical"),
            length: num("ruler.length", 600.0),
            lock: get("ruler.lock").as_bool().unwrap_or(false),
            readout: get("ruler.readout").as_bool().unwrap_or(true),
            blur: get("ruler.blur").as_bool().unwrap_or(false),
        }
    }
}

/// The colors the color buttons offer: each preset's (named "Ink background", "Ink ticks"),
/// then the active palette's.
struct Palette {
    colors: Vec<(Color, String)>,
}

impl Palette {
    fn read(cx: &mut Cx) -> Palette {
        let mut colors: Vec<(Color, String)> = Vec::new();
        let mut add = |color: Color, name: String| {
            if !colors.iter().any(|(c, _)| hex(*c) == hex(color)) {
                colors.push((color, name));
            }
        };
        for preset in Preset::ALL {
            let style = preset.style();
            for (value, part) in [
                (style.background, "background"),
                (style.foreground, "ticks"),
            ] {
                if let Some(c) = hex_color(value) {
                    let name = format!("{} {part}", preset_name(preset));
                    add(Color::from_rgba8(c.r(), c.g(), c.b(), 255), name);
                }
            }
        }
        let active = palette_tray::list(cx, None).into_iter().find(|p| p.active);
        if let Some(data) = active.and_then(|p| palette_tray::get(cx, &p.name)) {
            for c in data.colors {
                let [r, g, b, _] = c.color.to_rgba8();
                add(Color::from_rgba8(r, g, b, 255), c.name);
            }
        }
        Palette { colors }
    }

    fn items(&self) -> Vec<SwatchItem<'_>> {
        self.colors
            .iter()
            .map(|(color, name)| SwatchItem {
                color: *color,
                name: Some(name.as_str()),
            })
            .collect()
    }
}

/// The dialog's groups.
fn content(ui: &mut Ui, cx: &mut Cx) {
    let tokens = cx.tokens;
    let now = Current::read(cx);
    let ctx = ui.ctx().clone();
    let mut s = state(&ctx);

    Group::new(&tokens)
        .title(PRESETS)
        .show_custom(ui, |ui| presets(ui, cx, &now.preset));

    let palette = Palette::read(cx);
    let items = palette.items();
    Group::new(&tokens).title(APPEARANCE).show(ui, |rows| {
        let mut background = now.background;
        if rows
            .row(PrefRow::new(BACKGROUND).color(&mut background, &items))
            .changed()
        {
            run(
                cx,
                "ruler.style.set",
                json!({ "background": hex(background) }),
            );
        }
        let mut foreground = now.foreground;
        if rows
            .row(PrefRow::new(TICKS).color(&mut foreground, &items))
            .changed()
        {
            run(
                cx,
                "ruler.style.set",
                json!({ "foreground": hex(foreground) }),
            );
        }
        let mut opacity = s.dragging.map_or(now.opacity, |p| p as f64);
        let slider = rows.row(PrefRow::new(OPACITY).slider(&mut opacity, opacity_number()));
        if let Some(save) = opacity_drag(&mut s, &slider, opacity, now.opacity) {
            run(cx, "ruler.style.set", json!({ "opacity": save }));
        }
        if slider.dragged() {
            ctx.request_repaint();
        }
        let mut blur = now.blur;
        let mut row = PrefRow::new(BLUR);
        if let Some(note) = super::blur::note(cx.session()) {
            row = row.subtitle(note);
        }
        if rows.row(row.switch(&mut blur)).changed() {
            run(cx, "ruler.blur.set", json!({ "on": blur }));
        }
        let mut thickness = now.thickness;
        if rows
            .row(PrefRow::new(THICKNESS).spin(&mut thickness, thickness_number()))
            .changed()
        {
            run(
                cx,
                "ruler.style.set",
                json!({ "thickness": int(thickness) }),
            );
        }
        let mut font_size = now.font_size;
        if rows
            .row(PrefRow::new(FONT_SIZE).spin(&mut font_size, font_size_number()))
            .changed()
        {
            run(
                cx,
                "ruler.style.set",
                json!({ "font_size": int(font_size) }),
            );
        }
    });
    set_state(&ctx, s);

    Group::new(&tokens).title(RULER).show(ui, |rows| {
        let mut orientation = usize::from(!now.horizontal);
        if rows
            .row(PrefRow::new(ORIENTATION).combo(&mut orientation, &ORIENTATIONS))
            .changed()
        {
            let value = if orientation == 0 {
                "horizontal"
            } else {
                "vertical"
            };
            run(cx, "ruler.orientation.set", json!({ "value": value }));
        }
        let mut length = now.length;
        if rows
            .row(PrefRow::new(LENGTH).spin(&mut length, length_number()))
            .changed()
        {
            run(cx, "ruler.length.set", json!({ "px": int(length) }));
        }
        let mut lock = now.lock;
        if rows.row(PrefRow::new(LOCK).switch(&mut lock)).changed() {
            run(cx, "ruler.lock.set", json!({ "on": lock }));
        }
        let mut readout = now.readout;
        if rows
            .row(PrefRow::new(READOUT).switch(&mut readout))
            .changed()
        {
            run(cx, "ruler.readout.set", json!({ "on": readout }));
        }
    });

    if cfg!(target_os = "linux") {
        Group::new(&tokens)
            .title(WINDOW)
            .description(GNOME_NOTE)
            .show(ui, |rows| {
                let mut clicked = false;
                let row = PrefRow::new(KEEP_ON_TOP)
                    .subtitle(KEEP_ON_TOP_NOTE)
                    .custom(|ui| {
                        let r = ui.add(Button::new(&tokens, KEEP_ON_TOP_BUTTON));
                        clicked = r.clicked();
                        r
                    });
                rows.row(row);
                if clicked {
                    run(cx, "ruler.keep_on_top", json!({}));
                }
            });
    }
}

/// Follows an opacity slider for one frame: while it is dragged, `state` holds the dragged
/// `value` for the ruler to preview. Returns the percent to save, once at the end of a drag,
/// or at once for a click or a key step, and only when it differs from the `saved` one.
fn opacity_drag(state: &mut State, slider: &Response, value: f64, saved: f64) -> Option<i64> {
    let percent = int(value);
    if slider.dragged() {
        state.dragging = Some(percent);
        return None;
    }
    // The drag ended: save what it last showed.
    let save = match state.dragging.take() {
        Some(dragged) => Some(dragged),
        None if slider.changed() => Some(percent),
        None => None,
    };
    save.filter(|p| *p != int(saved))
}

/// The preset cards: a small ruler in each preset's style over its name, the current one
/// ringed. A click applies the preset.
fn presets(ui: &mut Ui, cx: &mut Cx, current: &str) {
    let tokens = cx.tokens;
    let g = tokens.spacing.grid;
    let gap = 2.0 * g;
    let n = Preset::ALL.len() as f32;
    let width = ((ui.available_width() - gap * (n - 1.0)) / n).floor();
    let size = Vec2::new(width, 15.0 * g);
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for preset in Preset::ALL {
            let selected = current == preset.id();
            if preset_card(ui, &tokens, preset, selected, size).clicked() {
                chosen = Some(preset);
            }
        }
    });
    if let Some(preset) = chosen {
        run(cx, "ruler.preset.apply", json!({ "name": preset.id() }));
    }
}

/// One preset card.
fn preset_card(
    ui: &mut Ui,
    tokens: &Tokens,
    preset: Preset,
    selected: bool,
    size: Vec2,
) -> Response {
    let g = tokens.spacing.grid;
    let c = &tokens.colors;
    let name = preset_name(preset);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let radius = CornerRadius::same(tokens.radii.card);
    let fill = if response.hovered() {
        c.card_bg_raised
    } else {
        c.card_bg
    };
    painter.rect_filled(rect, radius, fill);
    if selected {
        painter.rect_stroke(rect, radius, Stroke::new(2.0, c.fg), StrokeKind::Inside);
    } else if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, c.accent_bg),
            StrokeKind::Inside,
        );
    }

    let style = preset.style();
    let color = |hex: &str, or: Color32| hex_color(hex).unwrap_or(or);
    let mini = draw::Style {
        horizontal: true,
        background: color(style.background, Color32::WHITE),
        foreground: color(style.foreground, Color32::BLACK),
        opacity: (style.opacity as f32 / 100.0).clamp(0.0, 1.0),
        font_size: 8.0,
        readout: false,
    };
    let ruler = Rect::from_min_size(
        rect.min + Vec2::new(2.0 * g, 2.0 * g),
        Vec2::new(rect.width() - 4.0 * g, 5.0 * g),
    );
    draw::paint(painter, ruler, &mini, None, tokens);

    let text = if selected { c.fg } else { c.fg_dim };
    let galley =
        painter.layout_no_wrap(name.to_string(), TextStyle::Body.resolve(ui.style()), text);
    let at = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.max.y - 1.5 * g - galley.size().y,
    );
    painter.galley(at, galley, text);
    response
}

/// A whole number of a control's value.
fn int(value: f64) -> i64 {
    value.round() as i64
}

/// Runs a dialog command. A failure is the dispatcher's to report (it toasts errors).
fn run(cx: &mut Cx, id: &str, params: Value) {
    let _ = cx.run(id, params);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_drops_alpha_and_is_uppercase() {
        assert_eq!(hex(Color::from_rgba8(0x1e, 0x1e, 0x1e, 0x80)), "#1E1E1E");
        assert_eq!(hex(Color::from_rgba8(0xf6, 0xd3, 0x2d, 255)), "#F6D32D");
    }

    #[test]
    fn numbers_match_the_setting_ranges() {
        assert_eq!(thickness_number().clamp(4.0), 16.0);
        assert_eq!(thickness_number().clamp(999.0), 256.0);
        assert_eq!(font_size_number().clamp(100.0), 48.0);
        assert_eq!(length_number().clamp(1e9), 16384.0);
        assert_eq!(opacity_number().format(85.0), "85%");
    }

    #[test]
    fn int_rounds() {
        assert_eq!(int(84.6), 85);
        assert_eq!(int(15.4), 15);
    }
}
