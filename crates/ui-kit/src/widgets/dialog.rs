//! The Adwaita-style alert dialog (docs/ux-guidelines.md §6): a heading, a body and a row of
//! responses over a dimmed window. It is only for decisions, so the default response (the one
//! Enter picks and that has focus when the dialog opens) is always a safe one: a destructive
//! response can never be the default. Esc picks the close response, which is the safe one too.
//! Clicking outside does nothing.

use egui::{
    Align, Area, CornerRadius, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Order, Role,
    Stroke, Ui, Vec2, WidgetInfo,
};

use super::button::{Button, ButtonKind};
use crate::Tokens;
use crate::tokens::title_large_style;

/// How a response button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// A raised button. Safe.
    Default,
    /// The accent fill. Safe.
    Suggested,
    /// The destructive fill. Never the default.
    Destructive,
}

/// Dialog metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogMetrics {
    pub width: f32,
    pub radius: u8,
    pub padding: f32,
}

pub fn metrics(tokens: &Tokens) -> DialogMetrics {
    let g = tokens.spacing.grid;
    DialogMetrics {
        width: 93.0 * g,
        radius: tokens.radii.window,
        padding: 6.0 * g,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    id: String,
    label: String,
    appearance: Appearance,
}

/// An alert dialog. Build it, then call [`AlertDialog::show`] every frame while it is open; it
/// returns the id of the chosen response once, and the caller closes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertDialog {
    id: Id,
    heading: String,
    body: Option<String>,
    choices: Vec<Choice>,
    default: Option<String>,
    close: Option<String>,
}

impl AlertDialog {
    pub fn new(
        id_source: impl std::hash::Hash + std::fmt::Debug,
        heading: impl Into<String>,
    ) -> AlertDialog {
        AlertDialog {
            id: Id::unique(id_source),
            heading: heading.into(),
            body: None,
            choices: Vec::new(),
            default: None,
            close: None,
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Adds a response, left to right.
    pub fn response(
        mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        appearance: Appearance,
    ) -> Self {
        self.choices.push(Choice {
            id: id.into(),
            label: label.into(),
            appearance,
        });
        self
    }

    /// Asks for `id` as the default. A destructive or unknown response is ignored.
    pub fn default_response(mut self, id: impl Into<String>) -> Self {
        self.default = Some(id.into());
        self
    }

    /// The response Esc picks. A destructive or unknown response is ignored.
    pub fn close_response(mut self, id: impl Into<String>) -> Self {
        self.close = Some(id.into());
        self
    }

    fn safe(&self, id: Option<&str>) -> Option<&str> {
        let id = id?;
        self.choices
            .iter()
            .find(|c| c.id == id && c.appearance != Appearance::Destructive)
            .map(|c| c.id.as_str())
    }

    fn first_safe(&self) -> Option<&str> {
        self.choices
            .iter()
            .find(|c| c.appearance != Appearance::Destructive)
            .map(|c| c.id.as_str())
    }

    /// The response Esc picks: the close response if safe, else the first safe response.
    pub fn close_id(&self) -> Option<&str> {
        self.safe(self.close.as_deref())
            .or_else(|| self.first_safe())
    }

    /// The default response: the requested default if safe, else the close response.
    pub fn default_id(&self) -> Option<&str> {
        self.safe(self.default.as_deref())
            .or_else(|| self.close_id())
    }

    /// The egui id of the button for response `id`, for focus checks.
    pub fn button_id(&self, id: &str) -> Id {
        self.id.with(("response", id))
    }

    /// Shows the dialog. Returns the chosen response id on the frame it is chosen.
    pub fn show(&self, tokens: &Tokens, ctx: &egui::Context) -> Option<String> {
        let m = metrics(tokens);
        let c = &tokens.colors;
        let g = tokens.spacing.grid;
        let frame = Frame::new()
            .fill(c.popover_bg)
            .corner_radius(CornerRadius::same(m.radius))
            .shadow(tokens.shadows.large)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::same(m.padding as i8));
        let area = Area::new(self.id)
            .order(Order::Foreground)
            .kind(egui::UiKind::Modal)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO);
        let default = self.default_id().map(str::to_string);
        // The dialog opens on the first pass it is shown after a pass it was not, however the
        // caller closed it.
        let shown_key = self.id.with("shown-pass");
        let pass = ctx.cumulative_pass_nr();
        let last = ctx.data(|d| d.get_temp::<u64>(shown_key));
        let first_frame = !matches!(last, Some(p) if p + 1 >= pass);
        ctx.data_mut(|d| d.insert_temp(shown_key, pass));

        let mut chosen = None;
        let modal = Modal::new(self.id)
            .area(area)
            .frame(frame)
            .backdrop_color(c.shadow)
            .show(ctx, |ui: &mut Ui| {
                ui.set_width(m.width - 2.0 * m.padding);
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0 * g;
                    let heading = ui.label(
                        egui::RichText::new(&self.heading)
                            .text_style(title_large_style())
                            .color(c.fg),
                    );
                    let text = self.heading.clone();
                    heading.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &text));
                    if let Some(body) = &self.body {
                        ui.label(egui::RichText::new(body).color(c.fg_dim));
                    }
                    ui.add_space(g);
                    let count = self.choices.len().max(1) as f32;
                    let spacing = 3.0 * g;
                    let each = ((ui.available_width() - spacing * (count - 1.0)) / count).floor();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        for choice in &self.choices {
                            let kind = match choice.appearance {
                                Appearance::Default => ButtonKind::Raised,
                                Appearance::Suggested => ButtonKind::Accent,
                                Appearance::Destructive => ButtonKind::Destructive,
                            };
                            let button_id = self.button_id(&choice.id);
                            let r = ui
                                .push_id(button_id, |ui| {
                                    ui.add(
                                        Button::new(tokens, &choice.label)
                                            .kind(kind)
                                            .min_width(each),
                                    )
                                })
                                .inner;
                            if default.as_deref() == Some(choice.id.as_str()) {
                                ctx.data_mut(|d| d.insert_temp(button_id, r.id));
                                if first_frame {
                                    r.request_focus();
                                }
                            }
                            if r.clicked() {
                                chosen = Some(choice.id.clone());
                            }
                        }
                    });
                });
            });
        if chosen.is_none() && modal.is_top_modal && !modal.any_popup_open {
            let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if esc {
                chosen = self.close_id().map(str::to_string);
            }
        }
        if chosen.is_some() {
            ctx.data_mut(|d| d.remove::<u64>(shown_key));
        }
        chosen
    }

    /// The egui id of the default response's button, once the dialog has been shown.
    pub fn default_button(&self, ctx: &egui::Context) -> Option<Id> {
        let id = self.default_id()?;
        ctx.data(|d| d.get_temp::<Id>(self.button_id(id)))
    }
}
