//! The header bar (docs/ux-guidelines.md §2, §8): 48 px in `headerbar_bg` with a bottom
//! border, start content, a centered title and subtitle, end content, and the window buttons
//! where GNOME's `button-layout` setting puts them. Anchan draws its own decorations, so the
//! header bar reports window button clicks and the caller runs the matching command.

use egui::{
    Align, CornerRadius, FontId, Layout, Pos2, Rect, Role, Sense, Stroke, TextStyle, Ui, UiBuilder,
    Vec2, WidgetInfo,
};

use super::button::{Button, Icon};
use crate::Tokens;
use crate::fonts;

/// Header bar metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderBarMetrics {
    pub height: f32,
    /// Space between the bar's edges and its content.
    pub padding_x: f32,
    /// Space between items at the start and end.
    pub spacing: f32,
}

/// The metrics every header bar uses.
pub fn metrics(tokens: &Tokens) -> HeaderBarMetrics {
    let g = tokens.spacing.grid;
    HeaderBarMetrics {
        height: 12.0 * g,
        padding_x: 1.5 * g,
        spacing: 1.5 * g,
    }
}

/// A window button in the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

impl WindowButton {
    /// The accessible name and tooltip.
    pub fn name(self) -> &'static str {
        match self {
            WindowButton::Minimize => "Minimize",
            WindowButton::Maximize => "Maximize",
            WindowButton::Close => "Close",
        }
    }

    /// The icon drawn in the button.
    fn icon(self) -> Icon {
        match self {
            WindowButton::Minimize => Icon::Minimize,
            WindowButton::Maximize => Icon::Maximize,
            WindowButton::Close => Icon::Close,
        }
    }
}

/// Where the window buttons go, parsed from GNOME's
/// `org.gnome.desktop.wm.preferences button-layout` (`"appmenu:minimize,maximize,close"`).
/// Names before the colon go at the start, names after it at the end. Unknown names
/// (`appmenu`, `icon`, `spacer`) are skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ButtonLayout {
    pub start: Vec<WindowButton>,
    pub end: Vec<WindowButton>,
}

impl ButtonLayout {
    /// GNOME's default: only close, at the end.
    pub fn gnome_default() -> ButtonLayout {
        ButtonLayout {
            start: Vec::new(),
            end: vec![WindowButton::Close],
        }
    }

    /// Parses a `button-layout` value. A value without a colon puts every button at the end.
    pub fn parse(value: &str) -> ButtonLayout {
        let side = |s: &str| {
            s.split(',')
                .filter_map(|name| match name.trim() {
                    "minimize" => Some(WindowButton::Minimize),
                    "maximize" => Some(WindowButton::Maximize),
                    "close" => Some(WindowButton::Close),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        match value.split_once(':') {
            Some((start, end)) => ButtonLayout {
                start: side(start),
                end: side(end),
            },
            None => ButtonLayout {
                start: Vec::new(),
                end: side(value),
            },
        }
    }
}

/// What happened in the header bar this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderBarOutput<S, E> {
    /// What the start content returned.
    pub start: S,
    /// What the end content returned.
    pub end: E,
    /// The window button clicked this frame, if any.
    pub window: Option<WindowButton>,
    /// Where the bar was drawn.
    pub rect: Rect,
}

/// A header bar. Fill it with [`HeaderBar::show`].
pub struct HeaderBar<'t> {
    tokens: &'t Tokens,
    title: String,
    subtitle: Option<String>,
    layout: ButtonLayout,
    top_radius: u8,
}

impl<'t> HeaderBar<'t> {
    /// A bar titled `title`, with GNOME's default button layout.
    pub fn new(tokens: &'t Tokens, title: impl Into<String>) -> HeaderBar<'t> {
        HeaderBar {
            tokens,
            title: title.into(),
            subtitle: None,
            layout: ButtonLayout::gnome_default(),
            top_radius: 0,
        }
    }

    /// Dim text under the title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Rounds the bar's top corners, for a bar at the top of a rounded window
    /// ([`super::window::radius`]).
    pub fn top_radius(mut self, radius: u8) -> Self {
        self.top_radius = radius;
        self
    }

    /// The window button layout (from the system on GNOME).
    pub fn button_layout(mut self, layout: ButtonLayout) -> Self {
        self.layout = layout;
        self
    }

    /// Shows the bar over the available width. `start` and `end` add the content at each side
    /// (laid out left to right and right to left), inside the window buttons.
    pub fn show<S, E>(
        self,
        ui: &mut Ui,
        start: impl FnOnce(&mut Ui) -> S,
        end: impl FnOnce(&mut Ui) -> E,
    ) -> HeaderBarOutput<S, E> {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), m.height), Sense::hover());
        let painter = ui.painter();
        let top = CornerRadius {
            nw: self.top_radius,
            ne: self.top_radius,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(rect, top, c.headerbar_bg);
        painter.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, c.border));

        let inner = rect.shrink2(Vec2::new(m.padding_x, 0.0));
        let mut window = None;
        let tokens = self.tokens;
        let mut side = |ui: &mut Ui, buttons: &[WindowButton]| {
            for b in buttons {
                let r = ui.add(Button::icon(tokens, b.icon(), b.name()));
                if r.clicked() {
                    window = Some(*b);
                }
            }
        };

        let mut start_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        start_ui.spacing_mut().item_spacing.x = m.spacing;
        side(&mut start_ui, &self.layout.start);
        let start_out = start(&mut start_ui);
        let start_right = start_ui.min_rect().max.x;

        let mut end_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::right_to_left(Align::Center)),
        );
        end_ui.spacing_mut().item_spacing.x = m.spacing;
        // Laid out right to left, so the last button comes first.
        let end_buttons: Vec<WindowButton> = self.layout.end.iter().rev().copied().collect();
        side(&mut end_ui, &end_buttons);
        let end_out = end(&mut end_ui);
        let end_left = end_ui.min_rect().min.x;

        self.title_block(
            ui,
            rect,
            start_right.max(inner.min.x),
            end_left.min(inner.max.x),
        );
        HeaderBarOutput {
            start: start_out,
            end: end_out,
            window,
            rect,
        }
    }

    /// The title and subtitle, centered on the bar, squeezed between the two sides if needed.
    fn title_block(&self, ui: &mut Ui, bar: Rect, left: f32, right: f32) {
        let c = &self.tokens.colors;
        let t = &self.tokens.type_scale;
        let painter = ui.painter();
        let title =
            painter.layout_no_wrap(self.title.clone(), FontId::new(t.body, fonts::bold()), c.fg);
        let subtitle = self.subtitle.as_ref().map(|s| {
            painter.layout_no_wrap(s.clone(), TextStyle::Small.resolve(ui.style()), c.fg_dim)
        });
        let width = title
            .size()
            .x
            .max(subtitle.as_ref().map_or(0.0, |s| s.size().x));
        let height = title.size().y + subtitle.as_ref().map_or(0.0, |s| s.size().y);
        let gap = self.tokens.spacing.grid;
        let mut cx = bar.center().x;
        if cx - width / 2.0 < left + gap {
            cx = left + gap + width / 2.0;
        }
        if cx + width / 2.0 > right - gap {
            cx = right - gap - width / 2.0;
        }
        let block = Rect::from_center_size(Pos2::new(cx, bar.center().y), Vec2::new(width, height));
        let clip = Rect::from_x_y_ranges(left..=right, bar.y_range());
        let painter = ui.painter().with_clip_rect(clip);
        let title_h = title.size().y;
        let title_w = title.size().x;
        painter.galley(
            Pos2::new(block.center().x - title_w / 2.0, block.min.y),
            title,
            c.fg,
        );
        if let Some(s) = subtitle {
            let w = s.size().x;
            painter.galley(
                Pos2::new(block.center().x - w / 2.0, block.min.y + title_h),
                s,
                c.fg_dim,
            );
        }
        let id = ui.scope_id().with("headerbar-title");
        let response = ui.interact(block, id, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::TitleBar, true, &self.title));
        if let Some(sub) = &self.subtitle {
            let sub = sub.clone();
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(sub));
        }
    }
}
