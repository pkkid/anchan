//! The eyedropper loupe (docs/ux-guidelines.md §7 Pick, docs/product.md §3 Eyedropper): a
//! full-screen window over the frozen screenshot, with the round magnifier, the value pill, the
//! hint bar and, during a multi-pick, the bar of added colors.
//!
//! The app shows it as its own viewport while `cx.session().loupe()` is `Some` (after
//! `pick.loupe.open`) and calls [`show`] with the window's whole area. Escape resolves through
//! the keymap (`loupe` context) to `pick.loupe.cancel`; closing the window cancels too.
//!
//! The target pixel, the zoom and the pointer are view state, kept in egui memory for as long
//! as the loupe stays open (a loupe opened again starts fresh at the screen's center):
//!
//! - Moving the pointer moves the target; while Shift is held it moves a quarter as far
//!   (precision). Arrows nudge 1 px, Shift+arrows 10 px.
//! - The wheel, `+` and `-` zoom between [`ZOOMS`] pixels across.
//! - A click (or Enter) runs `pick.loupe.commit { x, y }`; Ctrl+click adds `add: true`. Enter
//!   during a multi-pick runs `pick.loupe.finish` instead.
//!
//! The frozen screen is drawn fitted to the window, so `x` and `y` are always pixels of the
//! frozen image (physical pixels) whatever the window's scale.

use egui::epaint::{Mesh, Vertex};
use egui::{
    Align, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Modifiers, Pos2,
    Rect, Role, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::checker::{cached_texture, color32, ink, paper};
use shade_ui_kit::widgets::pill::{Hint, HintBar, PILL_HEIGHT, ValuePill};

use crate::dispatch::Cx;

/// Diameter of the magnifier in points.
pub const DIAMETER: f32 = 210.0;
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

/// Ring around the magnifier.
const RING: f32 = 4.0;
/// Gap between the magnifier and the pointer when it flips aside, and between it and the pill.
const GAP: f32 = 12.0;
/// Margin of the hint bar and the multi-pick bar from the window's edges.
const EDGE: f32 = 24.0;
/// Segments of the magnifier's circle.
const SEGMENTS: usize = 96;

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
    /// The frozen screen as a texture, with the key of the image it was made from.
    backdrop: Option<(ImageKey, TextureHandle)>,
}

impl Default for State {
    fn default() -> State {
        State {
            pass: 0,
            target: None,
            pointer: None,
            zoom: DEFAULT_ZOOM,
            backdrop: None,
        }
    }
}

/// Identifies a frozen image cheaply: its buffer and size.
type ImageKey = (usize, u32, u32);

/// What one frame needs from the open loupe, copied out so commands can run after.
struct Frozen {
    width: u32,
    height: u32,
    key: ImageKey,
    picks: Vec<Color>,
}

/// Draws the loupe over `rect` and handles its input.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("shade-loupe");
    let frozen = match cx.session().loupe() {
        Some(l) => {
            let image = l.image();
            Frozen {
                width: image.width(),
                height: image.height(),
                key: (
                    image.pixels().as_ptr() as usize,
                    image.width(),
                    image.height(),
                ),
                picks: l.picks().to_vec(),
            }
        }
        None => return,
    };
    if frozen.width == 0 || frozen.height == 0 {
        return;
    }

    let pass = ctx.cumulative_pass_nr();
    let mut state: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if state.pass + 1 < pass || state.pass > pass {
        // The loupe was closed since the last frame shown: start over.
        state = State::default();
    }
    state.pass = pass;

    let view = View::new(rect, frozen.width, frozen.height);
    let response = ui.interact(rect, id.with("surface"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, LABEL));

    let action = handle_input(&ctx, &response, &view, &mut state, &frozen);
    ctx.data_mut(|d| d.insert_temp(id, state.clone()));
    // Picks block on the desktop, so they run a frame later (`Dispatcher::pump`); a second
    // press before then is dropped rather than picking twice.
    if let Some(action) = action.filter(|_| cx.busy().is_none()) {
        run(cx, action);
        if cx.session().loupe().is_none() {
            return;
        }
    }

    let t = cx.tokens;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ink(&t));
    let texture = backdrop(&ctx, cx, &mut state, frozen.key);
    if let Some(texture) = &texture {
        painter.image(
            texture.id(),
            view.image,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    ctx.data_mut(|d| d.insert_temp(id, state.clone()));

    let target = view.clamp(state.target.unwrap_or_else(|| view.center()));
    let (px, py) = view.pixel(target);
    let point = view.screen_point(px, py);
    let color = cx.session().loupe().and_then(|l| l.image().pixel(px, py));

    let cells = ZOOMS.get(state.zoom).copied().unwrap_or(15);
    let placement = place(rect, point, view.cell());
    if placement.flipped {
        target_square(
            &painter,
            &t,
            Rect::from_center_size(point, Vec2::splat(view.cell().max(6.0))),
        );
    }
    magnifier(ui, cx, placement.center, (px, py), cells, id);
    ctx.set_cursor_icon(if placement.flipped {
        CursorIcon::Crosshair
    } else {
        CursorIcon::None
    });

    value_pill(ui, &t, rect, &placement, color, (px, py));
    hint_bar(ui, &t, rect, !frozen.picks.is_empty());
    if !frozen.picks.is_empty() {
        let palette = active_palette(cx);
        multi_bar(ui, &t, rect, palette.as_deref(), &frozen.picks);
    }
}

/// A command the loupe runs this frame.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Commit { x: u32, y: u32, add: bool },
    Finish,
}

fn run(cx: &mut Cx, action: Action) {
    let _ = match action {
        Action::Commit { x, y, add: false } => {
            cx.run("pick.loupe.commit", json!({ "x": x, "y": y }))
        }
        Action::Commit { x, y, add: true } => {
            cx.run("pick.loupe.commit", json!({ "x": x, "y": y, "add": true }))
        }
        Action::Finish => cx.run("pick.loupe.finish", json!({})),
    };
}

/// Moves the target from the pointer, arrows and zoom keys, and returns the pick to run.
fn handle_input(
    ctx: &egui::Context,
    response: &egui::Response,
    view: &View,
    state: &mut State,
    frozen: &Frozen,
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
    if let Some(pos) = hover.filter(|p| view.screen.contains(*p)) {
        if state.pointer != Some(pos) {
            target = match state.pointer {
                Some(last) if shift => target + (pos - last) / view.scale * PRECISION,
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
    if enter && !frozen.picks.is_empty() {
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

/// How the frozen screen sits in the window.
#[derive(Debug, Clone, Copy)]
struct View {
    /// The window area.
    screen: Rect,
    /// Where the image is drawn: fitted and centered.
    image: Rect,
    /// Points per image pixel.
    scale: f32,
    width: u32,
    height: u32,
}

impl View {
    fn new(screen: Rect, width: u32, height: u32) -> View {
        let size = vec2(width as f32, height as f32);
        let scale = (screen.width() / size.x).min(screen.height() / size.y);
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let image = Rect::from_center_size(screen.center(), size * scale);
        View {
            screen,
            image,
            scale,
            width,
            height,
        }
    }

    /// The size of one image pixel on screen.
    fn cell(&self) -> f32 {
        self.scale
    }

    /// The middle pixel.
    fn center(&self) -> Vec2 {
        vec2((self.width / 2) as f32, (self.height / 2) as f32)
    }

    /// `target` kept inside the image.
    fn clamp(&self, target: Vec2) -> Vec2 {
        vec2(
            target.x.clamp(0.0, self.width.saturating_sub(1) as f32),
            target.y.clamp(0.0, self.height.saturating_sub(1) as f32),
        )
    }

    /// The image pixel under a screen point.
    fn pixel_at(&self, pos: Pos2) -> Vec2 {
        self.clamp((pos - self.image.min) / self.scale)
    }

    /// The whole pixel `target` lies in.
    fn pixel(&self, target: Vec2) -> (u32, u32) {
        let t = self.clamp(target);
        (t.x.floor() as u32, t.y.floor() as u32)
    }

    /// The screen center of a pixel.
    fn screen_point(&self, x: u32, y: u32) -> Pos2 {
        self.image.min + vec2(x as f32 + 0.5, y as f32 + 0.5) * self.scale
    }
}

/// Where the magnifier goes for a pointer at `point`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    /// The magnifier's center.
    center: Pos2,
    /// Whether it moved off the pointer to stay on screen.
    flipped: bool,
    /// Whether the value pill goes above the magnifier.
    pill_above: bool,
}

/// Centers the magnifier on the pointer, or, when that would leave the screen, puts it beside
/// the pointer on the side away from the near edges. The value pill goes below, or above when
/// there is no room below.
fn place(screen: Rect, point: Pos2, cell: f32) -> Placement {
    let r = DIAMETER / 2.0 + RING;
    let fits = |c: Pos2| {
        screen
            .shrink(1.0)
            .contains_rect(Rect::from_center_size(c, Vec2::splat(2.0 * r)))
    };
    let (center, flipped) = if fits(point) {
        (point, false)
    } else {
        let away = r + GAP + cell / 2.0;
        let inner = screen.shrink(1.0);
        let dx = if point.x - inner.left() < r {
            away
        } else if inner.right() - point.x < r {
            -away
        } else {
            0.0
        };
        let dy = if point.y - inner.top() < r {
            away
        } else if inner.bottom() - point.y < r {
            -away
        } else {
            0.0
        };
        (point + vec2(dx, dy), true)
    };
    let pill_bottom = center.y + r + GAP + PILL_HEIGHT;
    Placement {
        center,
        flipped,
        pill_above: pill_bottom > screen.bottom(),
    }
}

/// The frozen screen as a texture, made once per frozen image.
fn backdrop(
    ctx: &egui::Context,
    cx: &Cx,
    state: &mut State,
    key: ImageKey,
) -> Option<TextureHandle> {
    if let Some((k, tex)) = &state.backdrop
        && *k == key
    {
        return Some(tex.clone());
    }
    let loupe = cx.session().loupe()?;
    let image = loupe.image();
    let size = [
        usize::try_from(image.width()).ok()?,
        usize::try_from(image.height()).ok()?,
    ];
    let pixels = ColorImage::from_rgba_unmultiplied(size, image.pixels());
    let tex = ctx.load_texture("shade-loupe-frozen", pixels, TextureOptions::LINEAR);
    state.backdrop = Some((key, tex.clone()));
    Some(tex)
}

/// The round magnifier at `center`: `cells` × `cells` pixels around `pixel`, a grid and the
/// two-tone target on the middle pixel.
fn magnifier(ui: &Ui, cx: &Cx, center: Pos2, pixel: (u32, u32), cells: usize, id: Id) {
    let t = cx.tokens;
    let Some(loupe) = cx.session().loupe() else {
        return;
    };
    let image = loupe.image();
    let half = i64::try_from(cells / 2).unwrap_or(7);
    let (px, py) = (i64::from(pixel.0), i64::from(pixel.1));
    let mut colors = Vec::with_capacity(cells * cells);
    for dy in -half..=half {
        for dx in -half..=half {
            let at = |v: i64| u32::try_from(v).ok();
            let c = at(px + dx)
                .zip(at(py + dy))
                .and_then(|(x, y)| image.pixel(x, y))
                .map_or(Color32::TRANSPARENT, color32);
            colors.push(c);
        }
    }
    let crop = ColorImage::new([cells, cells], colors);
    let texture = cached_texture(
        ui.ctx(),
        id.with("magnifier"),
        crop,
        TextureOptions::NEAREST,
    );

    let painter = ui.painter();
    let r = DIAMETER / 2.0;
    let ring = Rect::from_center_size(center, Vec2::splat(DIAMETER + 2.0 * RING));
    painter.add(t.shadows.large.as_shape(ring, CornerRadius::same(u8::MAX)));
    painter.circle_filled(center, r, ink(&t));

    // A fan of triangles textured with the crop: the circle inscribed in the grid square.
    let mut mesh = Mesh::with_texture(texture.id());
    mesh.vertices.push(Vertex {
        pos: center,
        uv: pos2(0.5, 0.5),
        color: Color32::WHITE,
    });
    for i in 0..=SEGMENTS {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        mesh.vertices.push(Vertex {
            pos: center + d * r,
            uv: pos2(0.5 + d.x / 2.0, 0.5 + d.y / 2.0),
            color: Color32::WHITE,
        });
    }
    for i in 1..=SEGMENTS as u32 {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));

    // The pixel grid, as chords of the circle.
    let cell = DIAMETER / cells as f32;
    let line = Stroke::new(1.0, ink(&t).gamma_multiply(0.35));
    for i in 1..cells {
        let off = -r + i as f32 * cell;
        let half_chord = (r * r - off * off).max(0.0).sqrt();
        painter.line_segment(
            [
                center + vec2(off, -half_chord),
                center + vec2(off, half_chord),
            ],
            line,
        );
        painter.line_segment(
            [
                center + vec2(-half_chord, off),
                center + vec2(half_chord, off),
            ],
            line,
        );
    }

    target_square(
        painter,
        &t,
        Rect::from_center_size(center, Vec2::splat(cell)),
    );
    painter.circle_stroke(center, r + RING / 2.0, Stroke::new(RING, paper(&t)));
}

/// The two-tone target: a paper square outside an ink one, visible on any color.
fn target_square(painter: &egui::Painter, t: &Tokens, rect: Rect) {
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, paper(t)), StrokeKind::Outside);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, ink(t)), StrokeKind::Inside);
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
    let r = DIAMETER / 2.0 + RING;
    let c = placement.center;
    let (rect, layout) = if placement.pill_above {
        (
            Rect::from_min_max(
                pos2(screen.left(), screen.top()),
                pos2(screen.right(), c.y - r - GAP),
            ),
            Layout::bottom_up(Align::Center),
        )
    } else {
        (
            Rect::from_min_max(
                pos2(screen.left(), c.y + r + GAP),
                pos2(screen.right(), screen.bottom()),
            ),
            Layout::top_down(Align::Center),
        )
    };
    let rect = Rect::from_center_size(
        pos2(c.x, rect.center().y),
        vec2(DIAMETER * 2.0, rect.height()),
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

/// The name of the active palette, for the multi-pick bar.
fn active_palette(cx: &mut Cx) -> Option<String> {
    let list = cx.query("palette.list", json!({})).ok()?;
    list.get("palettes")?
        .as_array()?
        .iter()
        .find(|p| p.get("active").and_then(Value::as_bool) == Some(true))
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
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
    let response = ui.interact(rect, Id::unique("shade-loupe-multi"), Sense::hover());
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
    fn view_maps_pixels_both_ways_and_clamps() {
        let v = View::new(
            Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0)),
            800,
            400,
        );
        assert_eq!(v.scale, 0.5);
        assert_eq!(v.pixel(v.center()), (400, 200));
        assert_eq!(v.pixel(v.pixel_at(pos2(100.0, 50.0))), (200, 100));
        assert_eq!(v.pixel(vec2(-5.0, 9999.0)), (0, 399));
        assert_eq!(v.screen_point(0, 0), pos2(0.25, 0.25));
    }

    #[test]
    fn the_magnifier_flips_away_from_edges() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let mid = place(screen, screen.center(), 1.0);
        assert!(!mid.flipped && !mid.pill_above);
        assert_eq!(mid.center, screen.center());

        let corner = place(screen, pos2(10.0, 10.0), 1.0);
        assert!(corner.flipped);
        assert!(corner.center.x > 10.0 && corner.center.y > 10.0);

        let bottom_right = place(screen, pos2(995.0, 695.0), 1.0);
        assert!(bottom_right.flipped && bottom_right.pill_above);
        assert!(bottom_right.center.x < 995.0 && bottom_right.center.y < 695.0);
    }

    #[test]
    fn hex_is_upper_case_without_alpha() {
        assert_eq!(hex(Color::from_rgba8(0xc0, 0x61, 0xcb, 0xff)), "#C061CB");
    }
}
