//! Pills (docs/ux-guidelines.md §5):
//!
//! - [`ValuePill`]: a dark translucent capsule for readouts over content (loupe value, ruler
//!   readout, multi-pick bar), with an optional color dot.
//! - [`HintBar`]: the same capsule listing keys as small key caps followed by dim verbs.
//! - [`OsdPill`]: a floating bar, rounded 14, of icon buttons in groups split by thin
//!   separators. It reports which button was clicked.
//!
//! Value pills and hint bars sit over arbitrary content, so they use the neutral [`ink`] and
//! [`paper`] colors in both schemes, like libadwaita's OSD style.

use anchan_core::Color;
use egui::{
    Color32, CornerRadius, FontId, Galley, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};
use std::sync::Arc;

use crate::tokens::Tokens;
use crate::widgets::Icon;
use crate::widgets::checker::{color32, ink, paper};

/// Height of value pills and hint bars.
pub const PILL_HEIGHT: f32 = 28.0;
/// Corner radius of the OSD pill.
const OSD_RADIUS: u8 = 14;
/// Side of an OSD button.
const OSD_BUTTON: f32 = 32.0;
/// Inner padding of the OSD pill.
const OSD_PAD: f32 = 4.0;
/// Height, and smallest width, of a hint bar key cap.
const KEY_CAP: f32 = 18.0;
/// Diameter of the color dot in a value pill.
const DOT: f32 = 12.0;

/// The capsule fill: ink at 80%.
fn capsule_fill(t: &Tokens) -> Color32 {
    ink(t).gamma_multiply(0.8)
}

/// Dim text on a capsule.
fn capsule_dim(t: &Tokens) -> Color32 {
    paper(t).gamma_multiply(0.6)
}

/// Paints the capsule of a value pill or hint bar over `rect`: the large shadow and the fill.
fn paint_capsule(painter: &egui::Painter, t: &Tokens, rect: Rect) {
    let radius = CornerRadius::same((PILL_HEIGHT / 2.0) as u8);
    painter.add(t.shadows.large.as_shape(rect, radius));
    painter.rect_filled(rect, radius, capsule_fill(t));
}

/// A readout capsule. See the module docs.
#[derive(Debug, Clone)]
pub struct ValuePill<'a> {
    tokens: &'a Tokens,
    text: String,
    color: Option<Color>,
}

impl<'a> ValuePill<'a> {
    /// A pill reading `text` in the monospace face.
    pub fn new(tokens: &'a Tokens, text: impl Into<String>) -> Self {
        ValuePill {
            tokens,
            text: text.into(),
            color: None,
        }
    }

    /// A round dot of `color` before the text.
    pub fn color(mut self, color: Option<Color>) -> Self {
        self.color = color;
        self
    }

    /// Allocates and paints the pill. It names itself by its text.
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = self.tokens;
        let pad = 3.0 * t.spacing.grid;
        let galley = ui.painter().layout_no_wrap(
            self.text.clone(),
            FontId::monospace(t.type_scale.body),
            paper(t),
        );
        let dot = if self.color.is_some() {
            DOT + 2.0 * t.spacing.grid
        } else {
            0.0
        };
        let size = Vec2::new(2.0 * pad + dot + galley.size().x, PILL_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let text = self.text;
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
        let painter = ui.painter();
        paint_capsule(painter, t, rect);
        let mut x = rect.left() + pad;
        if let Some(c) = self.color {
            let center = Pos2::new(x + DOT / 2.0, rect.center().y);
            painter.circle_filled(center, DOT / 2.0, color32(c));
            painter.circle_stroke(center, DOT / 2.0, Stroke::new(1.0, capsule_dim(t)));
            x += dot;
        }
        let pos = Pos2::new(x, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, paper(t));
        response
    }
}

/// One entry of a hint bar: the keys to press and what they do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hint<'a> {
    pub keys: &'a [&'a str],
    pub verb: &'a str,
}

/// The bottom-center hint capsule. See the module docs.
#[derive(Debug, Clone, Copy)]
pub struct HintBar<'a> {
    tokens: &'a Tokens,
    hints: &'a [Hint<'a>],
}

/// One laid-out part of a hint bar, left to right.
enum Piece {
    Key(Arc<Galley>),
    Verb(Arc<Galley>),
    Gap(f32),
}

impl<'a> HintBar<'a> {
    /// A bar listing `hints` left to right.
    pub fn new(tokens: &'a Tokens, hints: &'a [Hint<'a>]) -> Self {
        HintBar { tokens, hints }
    }

    /// Allocates and paints the bar. It names itself by its hints ("Enter pick, Esc cancel").
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = self.tokens;
        let g = t.spacing.grid;
        let cap_pad = 1.5 * g;
        let key_font = FontId::monospace(t.type_scale.caption);
        let verb_font = FontId::proportional(t.type_scale.label);
        let mut pieces = Vec::new();
        for (i, hint) in self.hints.iter().enumerate() {
            if i > 0 {
                pieces.push(Piece::Gap(4.0 * g));
            }
            for key in hint.keys {
                let galley =
                    ui.painter()
                        .layout_no_wrap((*key).to_string(), key_font.clone(), paper(t));
                pieces.push(Piece::Key(galley));
                pieces.push(Piece::Gap(g));
            }
            let galley = ui.painter().layout_no_wrap(
                hint.verb.to_string(),
                verb_font.clone(),
                capsule_dim(t),
            );
            pieces.push(Piece::Gap(g));
            pieces.push(Piece::Verb(galley));
        }
        let width: f32 = pieces
            .iter()
            .map(|p| match p {
                Piece::Key(gal) => (gal.size().x + 2.0 * cap_pad).max(KEY_CAP),
                Piece::Verb(gal) => gal.size().x,
                Piece::Gap(w) => *w,
            })
            .sum();
        let pad = 3.0 * g;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width + 2.0 * pad, PILL_HEIGHT), Sense::hover());
        let text = self
            .hints
            .iter()
            .map(|h| format!("{} {}", h.keys.join("+"), h.verb))
            .collect::<Vec<_>>()
            .join(", ");
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));

        let painter = ui.painter();
        paint_capsule(painter, t, rect);
        let cy = rect.center().y;
        let mut x = rect.left() + pad;
        for piece in pieces {
            match piece {
                Piece::Key(galley) => {
                    let w = (galley.size().x + 2.0 * cap_pad).max(KEY_CAP);
                    let cap = Rect::from_min_size(
                        Pos2::new(x, cy - KEY_CAP / 2.0),
                        Vec2::new(w, KEY_CAP),
                    );
                    painter.rect_filled(cap, CornerRadius::same(4), paper(t).gamma_multiply(0.18));
                    painter.rect_stroke(
                        cap,
                        CornerRadius::same(4),
                        Stroke::new(1.0, paper(t).gamma_multiply(0.3)),
                        StrokeKind::Inside,
                    );
                    let pos = Pos2::new(
                        cap.center().x - galley.size().x / 2.0,
                        cy - galley.size().y / 2.0,
                    );
                    painter.galley(pos, galley, paper(t));
                    x += cap.width();
                }
                Piece::Verb(galley) => {
                    let pos = Pos2::new(x, cy - galley.size().y / 2.0);
                    let w = galley.size().x;
                    painter.galley(pos, galley, capsule_dim(t));
                    x += w;
                }
                Piece::Gap(w) => x += w,
            }
        }
        response
    }
}

/// One OSD button: an icon, the accessible name and tooltip, and an id it is reported by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsdButton<'a> {
    /// What [`OsdPill::show`] returns when this button is clicked.
    pub id: &'a str,
    /// The icon drawn in the button.
    pub icon: Icon,
    /// Accessible name and tooltip; the command label (docs/ux-guidelines.md §9).
    pub label: &'a str,
    /// Drawn pressed, as for a toggled mode.
    pub active: bool,
}

/// A floating bar of grouped icon buttons. See the module docs.
#[derive(Debug, Clone, Copy)]
pub struct OsdPill<'t, 'a> {
    tokens: &'t Tokens,
    groups: &'a [&'a [OsdButton<'a>]],
}

impl<'t, 'a> OsdPill<'t, 'a> {
    /// A pill of `groups` of buttons; empty groups are skipped.
    pub fn new(tokens: &'t Tokens, groups: &'a [&'a [OsdButton<'a>]]) -> Self {
        OsdPill { tokens, groups }
    }

    /// Paints the pill and returns the id of the button clicked this frame.
    pub fn show(self, ui: &mut Ui) -> Option<&'a str> {
        let t = self.tokens;
        let sep = 2.0 * t.spacing.grid + 1.0;
        let groups: Vec<&[OsdButton<'a>]> = self
            .groups
            .iter()
            .copied()
            .filter(|g| !g.is_empty())
            .collect();
        let buttons: usize = groups.iter().map(|g| g.len()).sum();
        let width = 2.0 * OSD_PAD
            + OSD_BUTTON * buttons as f32
            + sep * groups.len().saturating_sub(1) as f32;
        let height = OSD_BUTTON + 2.0 * OSD_PAD;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let radius = CornerRadius::same(OSD_RADIUS);
        {
            let painter = ui.painter();
            painter.add(t.shadows.large.as_shape(rect, radius));
            painter.rect_filled(rect, radius, t.colors.headerbar_bg);
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, t.colors.border),
                StrokeKind::Inside,
            );
        }
        let mut clicked = None;
        let mut x = rect.left() + OSD_PAD;
        let top = rect.top() + OSD_PAD;
        for (gi, group) in groups.iter().enumerate() {
            if gi > 0 {
                let cx = x + sep / 2.0;
                ui.painter().vline(
                    cx,
                    (top + 6.0)..=(top + OSD_BUTTON - 6.0),
                    Stroke::new(1.0, t.colors.border),
                );
                x += sep;
            }
            for button in group.iter() {
                let r = Rect::from_min_size(Pos2::new(x, top), Vec2::splat(OSD_BUTTON));
                let id = ui.scope_id().with(("anchan-osd", button.id));
                let response = ui.interact(r, id, Sense::click());
                let label = button.label;
                let active = button.active;
                response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
                let response = response.on_hover_text(label);
                let fill = if button.active {
                    Some(t.colors.accent_bg)
                } else if response.is_pointer_button_down_on() {
                    Some(t.colors.fg.gamma_multiply(0.3))
                } else if response.hovered() {
                    Some(t.colors.fg.gamma_multiply(0.15))
                } else {
                    None
                };
                let painter = ui.painter();
                let button_radius = CornerRadius::same(OSD_RADIUS - OSD_PAD as u8);
                if let Some(fill) = fill {
                    painter.rect_filled(r, button_radius, fill);
                }
                if response.has_focus() {
                    painter.rect_stroke(
                        r,
                        button_radius,
                        Stroke::new(2.0, t.colors.accent_fg),
                        StrokeKind::Inside,
                    );
                }
                let fg = if button.active { paper(t) } else { t.colors.fg };
                button.icon.paint(painter, r, fg);
                if response.clicked() {
                    clicked = Some(button.id);
                }
                x += OSD_BUTTON;
            }
        }
        clicked
    }
}
