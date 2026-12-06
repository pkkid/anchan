//! The eyedropper loupe (docs/ux-guidelines.md §7 Pick, docs/product.md §3 Eyedropper): a
//! full-screen window showing the frozen screenshot of its monitor 1:1, so it looks like the
//! desktop, with the magnifier, the value pill, the hint bar and, during a multi-pick,
//! the bar of added colors over it. The magnifier shows the frozen pixels under the pointer.
//! The screenshot is drawn rather than leaving the window see-through: a full-screen window's
//! transparency is up to the compositor and the driver, and some show black.
//!
//! The app shows it while `cx.session().loupe()` is `Some` (after `pick.loupe.open`), in the
//! root window (the root moves to it while it is open, see [`crate::app::next_root`]). [`draw`]
//! gets the window's whole area, what is frozen
//! ([`Frozen`]) and the frozen desktop's pixels of the monitor the window is on
//! ([`crate::monitor`]), mapped 1:1 onto the window, and returns the command to run. Escape
//! resolves through the keymap (`loupe` context) to `pick.loupe.cancel`; closing the window
//! cancels too.
//!
//! The target pixel, the zoom and the pointer are view state, kept in egui memory for as long
//! as the loupe stays open (a loupe opened again starts fresh at the monitor's center):
//!
//! - Moving the pointer moves the target; while Shift is held it moves a quarter as far
//!   (precision). Arrows nudge 1 px, Shift+arrows 10 px.
//! - The wheel, `+` and `-` zoom between [`ZOOMS`] pixels across.
//! - A click (or Enter) runs `pick.loupe.commit { x, y }`; Ctrl+click adds `add: true`. Enter
//!   during a multi-pick runs `pick.loupe.finish` instead.
//!
//! The magnifier stays centered on the target, even at the monitor's edges, where it is cut
//! off; the pointer is hidden under it. `x` and `y` are pixels of the frozen desktop (physical
//! pixels), whatever the window's scale.

use anchan_core::{Color, PixelRect, RgbaImage};
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::checker::{color32, ink, paper};
use anchan_ui_kit::widgets::pill::{Hint, HintBar, PILL_HEIGHT, ValuePill};
use egui::{
    Align, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Modifiers, Pos2, Rect, Role, Sense,
    Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::dispatch::Cx;
use crate::magnifier::{self, Lens, RING};
use crate::monitor::{Backdrop, Mapping};
use crate::palette_tray;

/// Side of the magnifier in points.
pub const SIZE: f32 = 165.0;
/// The pixels across the magnifier at each zoom, most zoomed out last. All odd, so one pixel
/// sits in the middle.
pub const ZOOMS: &[usize] = &[7, 9, 11, 15, 21, 31];
/// The starting zoom: 15 × 15 pixels.
pub const DEFAULT_ZOOM: usize = 3;
/// How far Shift+arrows nudge, in pixels.
pub const BIG_NUDGE: f32 = 10.0;
/// How far the target moves per pointer pixel in precision mode (Shift held).
pub const PRECISION: f32 = 0.25;
/// The accessible name of the loupe surface (it takes the clicks).
pub const LABEL: &str = "Loupe";

/// Gap between the magnifier and the value pill.
const GAP: f32 = 12.0;
/// Margin of the hint bar, the multi-pick bar and the value pill from the window's edges.
const EDGE: f32 = 24.0;
/// The value pill's widest text, in points, for keeping it on screen.
const PILL_WIDTH: f32 = 220.0;

/// The loupe's view state.
#[derive(Clone)]
struct State {
    /// The pass this state was last shown in; a gap means the loupe closed in between.
    pass: u64,
    /// The target, in frozen-screen pixels (fractional, so precision moves add up).
    target: Option<Vec2>,
    /// Where the pointer was last frame.
    pointer: Option<Pos2>,
    /// Index into [`ZOOMS`].
    zoom: usize,
    /// The frozen monitor as a texture.
    backdrop: Backdrop,
}

impl Default for State {
    fn default() -> State {
        State {
            pass: 0,
            target: None,
            pointer: None,
            zoom: DEFAULT_ZOOM,
            backdrop: Backdrop::default(),
        }
    }
}

/// What the loupe shows: the frozen desktop, the colors a multi-pick collected so far and the
/// active palette they go to.
#[derive(Debug, Clone, Copy)]
pub struct Frozen<'a> {
    pub image: &'a RgbaImage,
    pub picks: &'a [Color],
    pub palette: Option<&'a str>,
}

/// A command the loupe asks to run: `pick.loupe.commit` or `pick.loupe.finish`, with params.
pub type Request = (&'static str, Value);

/// Draws the loupe from the session over `rect` and runs the command it asks for. `area` is
/// the frozen desktop's pixels of the monitor the window is on ([`crate::monitor::area`]).
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx, area: Option<PixelRect>) {
    let t = cx.tokens;
    let palette = palette_tray::active(cx).map(|p| p.name);
    let Some(loupe) = cx.session().loupe() else {
        return;
    };
    let frozen = Frozen {
        image: loupe.image(),
        picks: loupe.picks(),
        palette: palette.as_deref(),
    };
    // Picks block on the desktop, so they run a frame later (`Dispatcher::pump`); a second
    // press before then is dropped rather than picking twice.
    let busy = cx.busy().is_some();
    if let Some((id, params)) = draw(ui, rect, &t, frozen, area, busy) {
        let _ = cx.run(id, params);
    }
}

/// Draws the loupe over `rect`, handles its input and returns the command to run. `area` is
/// the frozen desktop's pixels of the monitor the window is on; while it is `None` (the
/// compositor has not placed the window yet) nothing is drawn. While `busy`, a pick is on its
/// way and input asks for nothing more.
pub fn draw(
    ui: &mut Ui,
    rect: Rect,
    t: &Tokens,
    frozen: Frozen<'_>,
    area: Option<PixelRect>,
    busy: bool,
) -> Option<Request> {
    let ctx = ui.ctx().clone();
    let id = Id::unique("anchan-loupe");
    let picks = frozen.picks;
    let Some(area) = area.filter(|a| a.width > 0 && a.height > 0) else {
        // Look again soon: the compositor places the window in a frame or two.
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        return None;
    };

    let pass = ctx.cumulative_pass_nr();
    let mut state: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if state.pass + 1 < pass || state.pass > pass {
        // The loupe was closed since the last frame shown: start over.
        state = State::default();
    }
    state.pass = pass;

    let view = Mapping {
        window: rect,
        pixels: area,
    };
    let response = ui.interact(rect, id.with("surface"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, LABEL));

    let action = handle_input(&ctx, &response, &view, &mut state, !picks.is_empty());
    state.backdrop.paint(ui, frozen.image, &view);
    ctx.data_mut(|d| d.insert_temp(id, state.clone()));

    let target = view.clamp(state.target.unwrap_or_else(|| view.center()));
    let (px, py) = view.pixel(target);
    let point = view.point_of(vec2(px as f32 + 0.5, py as f32 + 0.5));
    let color = frozen.image.pixel(px, py);

    let cells = ZOOMS.get(state.zoom).copied().unwrap_or(15);
    let placement = place(rect, point);
    let lens = Lens {
        image: frozen.image,
        clip: area,
        pixel: (px, py),
        cells,
        size: SIZE,
    };
    magnifier::paint(ui, t, id, placement.center, lens);
    ctx.set_cursor_icon(CursorIcon::None);

    value_pill(ui, t, rect, &placement, color, (px, py));
    hint_bar(ui, t, rect, !picks.is_empty());
    if !picks.is_empty() {
        multi_bar(ui, t, rect, frozen.palette, picks);
    }
    action.filter(|_| !busy).map(request)
}

/// A command the loupe runs this frame.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Commit { x: u32, y: u32, add: bool },
    Finish,
}

fn request(action: Action) -> Request {
    match action {
        Action::Commit { x, y, add: false } => ("pick.loupe.commit", json!({ "x": x, "y": y })),
        Action::Commit { x, y, add: true } => {
            ("pick.loupe.commit", json!({ "x": x, "y": y, "add": true }))
        }
        Action::Finish => ("pick.loupe.finish", json!({})),
    }
}

/// Moves the target from the pointer, arrows and zoom keys, and returns the pick to run.
/// `multi`: a multi-pick is under way, so Enter finishes it.
fn handle_input(
    ctx: &egui::Context,
    response: &egui::Response,
    view: &Mapping,
    state: &mut State,
    multi: bool,
) -> Option<Action> {
    let mut target = view.clamp(state.target.unwrap_or_else(|| view.center()));

    let (hover, shift, command, scroll) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.modifiers.shift,
            // Ctrl as the click itself carried it, so a quick Ctrl release in the same
            // frame still adds. The macOS Command key counts as Ctrl, as in `keys`.
            i.modifiers.command
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            modifiers,
                            ..
                        } if modifiers.ctrl || modifiers.command
                    )
                }),
            i.events
                .iter()
                .map(|e| match e {
                    egui::Event::MouseWheel { delta, .. } => delta.y,
                    _ => 0.0,
                })
                .sum::<f32>(),
        )
    });
    if let Some(pos) = hover.filter(|p| view.window.contains(*p)) {
        if state.pointer != Some(pos) {
            target = match state.pointer {
                Some(last) if shift => target + (pos - last) * view.per_point() * PRECISION,
                _ => view.pixel_at(pos),
            };
        }
        state.pointer = Some(pos);
    }
    // A pointer that leaves and comes back to the same spot keeps the nudged target, so the
    // last position is kept while it is away.

    let (nudge, zoom, enter) = ctx.input_mut(|i| {
        let mut nudge = Vec2::ZERO;
        for (key, dir) in [
            (Key::ArrowLeft, vec2(-1.0, 0.0)),
            (Key::ArrowRight, vec2(1.0, 0.0)),
            (Key::ArrowUp, vec2(0.0, -1.0)),
            (Key::ArrowDown, vec2(0.0, 1.0)),
        ] {
            while i.consume_key(Modifiers::SHIFT, key) {
                nudge += dir * BIG_NUDGE;
            }
            while i.consume_key(Modifiers::NONE, key) {
                nudge += dir;
            }
        }
        let mut zoom = 0i32;
        for key in [Key::Plus, Key::Equals] {
            while i.consume_key(Modifiers::NONE, key) {
                zoom += 1;
            }
        }
        while i.consume_key(Modifiers::NONE, Key::Minus) {
            zoom -= 1;
        }
        let enter = i.consume_key(Modifiers::NONE, Key::Enter);
        (nudge, zoom, enter)
    });
    target = view.clamp(target + nudge);
    state.target = Some(target);

    let zoom = zoom + scroll_steps(scroll);
    state.zoom = zoom_index(state.zoom, zoom);

    let (x, y) = view.pixel(target);
    // Enter first: on a focused surface egui also reports Enter as a click.
    if enter && multi {
        Some(Action::Finish)
    } else if enter {
        Some(Action::Commit { x, y, add: false })
    } else if response.clicked() {
        Some(Action::Commit { x, y, add: command })
    } else {
        None
    }
}

/// One zoom step per wheel event: up zooms in.
fn scroll_steps(dy: f32) -> i32 {
    if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    }
}

/// The zoom index after `steps` (positive zooms in: fewer pixels across).
fn zoom_index(current: usize, steps: i32) -> usize {
    let last = ZOOMS.len().saturating_sub(1);
    let current = i64::try_from(current.min(last)).unwrap_or(0);
    let next = (current - i64::from(steps)).clamp(0, i64::try_from(last).unwrap_or(0));
    usize::try_from(next).unwrap_or(DEFAULT_ZOOM)
}

/// Where the magnifier goes for a target at `point`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    /// The magnifier's center: always the target's point, even at the window's edges.
    center: Pos2,
    /// Whether the value pill goes above the magnifier (no room below).
    pill_above: bool,
    /// Where the pill is centered across, kept on screen.
    pill_x: f32,
}

/// Centers the magnifier on `point`. The value pill goes below it, or above when there is no
/// room below, and slides across to stay on screen.
fn place(screen: Rect, point: Pos2) -> Placement {
    let r = SIZE / 2.0 + RING;
    let pill_bottom = point.y + r + GAP + PILL_HEIGHT + EDGE;
    let half = PILL_WIDTH / 2.0 + EDGE;
    let pill_x = if screen.width() > 2.0 * half {
        point.x.clamp(screen.left() + half, screen.right() - half)
    } else {
        screen.center().x
    };
    Placement {
        center: point,
        pill_above: pill_bottom > screen.bottom(),
        pill_x,
    }
}

/// The hex and coordinates under the magnifier (above it when there is no room below).
fn value_pill(
    ui: &mut Ui,
    t: &Tokens,
    screen: Rect,
    placement: &Placement,
    color: Option<Color>,
    pixel: (u32, u32),
) {
    let hex = color.map_or_else(String::new, hex);
    let text = format!("{hex}  x {}  y {}", pixel.0, pixel.1);
    let r = SIZE / 2.0 + RING;
    let c = placement.center;
    // Kept on screen even when the magnifier is cut off at the top or bottom edge.
    let (rect, layout) = if placement.pill_above {
        let bottom = (c.y - r - GAP).clamp(screen.top() + EDGE + PILL_HEIGHT, screen.bottom());
        (
            Rect::from_min_max(
                pos2(screen.left(), screen.top()),
                pos2(screen.right(), bottom),
            ),
            Layout::bottom_up(Align::Center),
        )
    } else {
        let top = (c.y + r + GAP).clamp(screen.top(), screen.bottom() - EDGE - PILL_HEIGHT);
        (
            Rect::from_min_max(
                pos2(screen.left(), top),
                pos2(screen.right(), screen.bottom()),
            ),
            Layout::top_down(Align::Center),
        )
    };
    let rect = Rect::from_center_size(
        pos2(placement.pill_x, rect.center().y),
        vec2(PILL_WIDTH * 2.0, rect.height()),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    ValuePill::new(t, text).color(color).show(&mut child);
}

/// The bottom-center key hints.
fn hint_bar(ui: &mut Ui, t: &Tokens, screen: Rect, multi: bool) {
    let mut hints = vec![
        Hint {
            keys: &["Click"],
            verb: "pick",
        },
        Hint {
            keys: &["Ctrl+Click"],
            verb: "add to palette",
        },
        Hint {
            keys: &["Arrows"],
            verb: "nudge",
        },
        Hint {
            keys: &["Shift"],
            verb: "precise",
        },
        Hint {
            keys: &["Scroll"],
            verb: "zoom",
        },
        Hint {
            keys: &["Esc"],
            verb: "cancel",
        },
    ];
    if multi {
        hints.insert(
            2,
            Hint {
                keys: &["Enter"],
                verb: "save",
            },
        );
    }
    let rect = screen.shrink2(vec2(EDGE, EDGE));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::bottom_up(Align::Center)),
    );
    HintBar::new(t, &hints).show(&mut child);
}

/// The top bar of a multi-pick: where the colors go, the colors so far, and how to save.
fn multi_bar(ui: &mut Ui, t: &Tokens, screen: Rect, palette: Option<&str>, picks: &[Color]) {
    let g = t.spacing.grid;
    let pad = 4.0 * g;
    let dot = 20.0;
    let height = 40.0;
    let title = match palette {
        Some(name) => format!("Adding to {name}"),
        None => "Adding to palette".to_string(),
    };
    let painter = ui.painter().clone();
    let title_g = painter.layout_no_wrap(
        title.clone(),
        FontId::proportional(t.type_scale.body),
        paper(t),
    );
    let hint_g = painter.layout_no_wrap(
        "Enter to save".to_string(),
        FontId::proportional(t.type_scale.label),
        paper(t).gamma_multiply(0.6),
    );
    // Show the newest colors when there are many.
    let shown = picks.len().min(12);
    let dots_w = shown as f32 * (dot + g) - g;
    let width = pad + title_g.size().x + 3.0 * pad + dots_w + 3.0 * pad + hint_g.size().x + pad;
    let rect = Rect::from_center_size(
        pos2(screen.center().x, screen.top() + EDGE + height / 2.0),
        vec2(width, height),
    );
    // Not allocated: the bar floats over the loupe and never resizes its window.
    let response = ui.interact(rect, Id::unique("anchan-loupe-multi"), Sense::hover());
    let label = format!("{title}, {} colors, Enter to save", picks.len());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    let radius = CornerRadius::same((height / 2.0) as u8);
    painter.add(t.shadows.large.as_shape(rect, radius));
    painter.rect_filled(rect, radius, ink(t).gamma_multiply(0.8));
    let cy = rect.center().y;
    let mut x = rect.left() + pad;
    let w = title_g.size().x;
    painter.galley(pos2(x, cy - title_g.size().y / 2.0), title_g, paper(t));
    x += w + 3.0 * pad;
    for c in &picks[picks.len() - shown..] {
        let center = pos2(x + dot / 2.0, cy);
        painter.circle_filled(center, dot / 2.0, color32(*c));
        painter.circle_stroke(
            center,
            dot / 2.0,
            Stroke::new(1.0, paper(t).gamma_multiply(0.6)),
        );
        x += dot + g;
    }
    x += 3.0 * pad - g;
    painter.galley(pos2(x, cy - hint_g.size().y / 2.0), hint_g, paper(t));
}

/// `#RRGGBB` of an opaque screen pixel, as the value pill shows it.
fn hex(c: Color) -> String {
    let [r, g, b, _] = c.to_rgba8();
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_stay_in_range() {
        assert_eq!(ZOOMS[DEFAULT_ZOOM], 15);
        assert_eq!(zoom_index(DEFAULT_ZOOM, 1), DEFAULT_ZOOM - 1);
        assert_eq!(zoom_index(DEFAULT_ZOOM, -1), DEFAULT_ZOOM + 1);
        assert_eq!(zoom_index(0, 5), 0);
        assert_eq!(zoom_index(ZOOMS.len() - 1, -5), ZOOMS.len() - 1);
        assert!(ZOOMS.iter().all(|z| z % 2 == 1));
    }

    #[test]
    fn the_magnifier_stays_on_the_pointer_and_the_pill_on_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let mid = place(screen, screen.center());
        assert_eq!(mid.center, screen.center());
        assert!(!mid.pill_above);
        assert_eq!(mid.pill_x, screen.center().x);

        let corner = place(screen, pos2(10.0, 10.0));
        assert_eq!(corner.center, pos2(10.0, 10.0), "never flips aside");
        assert!(!corner.pill_above);
        assert!(corner.pill_x - PILL_WIDTH / 2.0 >= EDGE);

        let bottom_right = place(screen, pos2(995.0, 695.0));
        assert_eq!(bottom_right.center, pos2(995.0, 695.0));
        assert!(bottom_right.pill_above);
        assert!(bottom_right.pill_x + PILL_WIDTH / 2.0 <= 1000.0 - EDGE);
    }

    #[test]
    fn hex_is_upper_case_without_alpha() {
        assert_eq!(hex(Color::from_rgba8(0xc0, 0x61, 0xcb, 0xff)), "#C061CB");
    }
}
