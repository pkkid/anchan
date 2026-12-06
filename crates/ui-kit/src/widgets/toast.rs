//! Toasts (docs/ux-guidelines.md §6): a short message in a floating pill at the bottom center,
//! led by an icon for a confirmation ("Copied" with a check), with an Undo button when the
//! action changed data, and a dismiss button. One toast shows at a time; later ones wait their
//! turn. A toast stays [`DEFAULT_SECONDS`], fading out over the last [`FADE_SECONDS`], unless
//! the pointer is over it, which holds it fully shown.

use std::collections::VecDeque;
use std::time::Duration;

use egui::{Align, Align2, Area, Id, Layout, Margin, Order, Role, Sense, Ui, Vec2, WidgetInfo};

use super::button::{Button, ICON_SIZE, Icon};
use super::floating_frame;
use crate::Tokens;

/// How long a toast stays up by default, in seconds.
pub const DEFAULT_SECONDS: f64 = 5.0;

/// How long a toast takes to fade out at the end of its time, in seconds.
pub const FADE_SECONDS: f64 = 0.4;

/// The time between frames while a toast fades.
const FADE_FRAME: Duration = Duration::from_millis(16);

/// One toast.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Identifies the toast in [`ToastEvent`]s.
    pub id: u64,
    pub title: String,
    /// Shows an Undo button.
    pub undo: bool,
    /// Leads the title, in the accent color.
    pub icon: Option<Icon>,
    pub seconds: f64,
}

impl Toast {
    /// A toast titled `title`, shown for [`DEFAULT_SECONDS`].
    pub fn new(id: u64, title: impl Into<String>) -> Toast {
        Toast {
            id,
            title: title.into(),
            undo: false,
            icon: None,
            seconds: DEFAULT_SECONDS,
        }
    }

    /// Adds an Undo button (the action changed data).
    pub fn with_undo(mut self) -> Self {
        self.undo = true;
        self
    }

    /// Leads the title with `icon`, for a confirmation such as "Copied".
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// How long the toast stays up, fade included.
    pub fn seconds(mut self, seconds: f64) -> Self {
        self.seconds = seconds;
        self
    }
}

/// What happened to a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastEvent {
    /// Undo was clicked; the caller runs the undo command.
    Undo(u64),
    /// The toast was dismissed or timed out.
    Dismissed(u64),
}

/// The toast queue of one window.
#[derive(Debug, Clone, Default)]
pub struct Toasts {
    queue: VecDeque<Toast>,
    /// When the front toast was first shown, in egui input time.
    shown_at: Option<f64>,
    /// The pointer was over the front toast last frame.
    held: bool,
}

impl Toasts {
    /// An empty queue.
    pub fn new() -> Toasts {
        Toasts::default()
    }

    /// Queues a toast. A toast with the same id replaces the queued one.
    pub fn push(&mut self, toast: Toast) {
        if let Some(i) = self.queue.iter().position(|t| t.id == toast.id) {
            self.queue[i] = toast;
            if i == 0 {
                self.shown_at = None;
            }
        } else {
            self.queue.push_back(toast);
        }
    }

    /// The toast on screen, if any.
    pub fn current(&self) -> Option<&Toast> {
        self.queue.front()
    }

    /// True when no toast is shown or waiting.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    fn pop(&mut self) -> Option<Toast> {
        self.shown_at = None;
        self.held = false;
        self.queue.pop_front()
    }

    /// Shows the front toast over `ui`'s window, bottom center. Returns what happened to it.
    pub fn show(&mut self, tokens: &Tokens, ui: &Ui) -> Option<ToastEvent> {
        let toast = self.queue.front()?.clone();
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let shown_at = *self.shown_at.get_or_insert(now);
        let c = &tokens.colors;
        let g = tokens.spacing.grid;
        let screen = ctx.content_rect();
        let area = Area::new(Id::unique(("anchan-toast", toast.id)))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(screen.center().x, screen.max.y - 3.0 * g))
            .interactable(true);
        let mut event = None;
        let frame = floating_frame(tokens, tokens.radii.window).inner_margin(Margin {
            left: (4.0 * g) as i8,
            right: (1.5 * g) as i8,
            top: (1.5 * g) as i8,
            bottom: (1.5 * g) as i8,
        });
        // Hovered last frame holds the toast fully shown; otherwise it fades over its end.
        let held_before = self.held;
        let left = toast.seconds - (now - shown_at);
        let opacity = if held_before { 1.0 } else { fade(left) };
        let shown = area.show(&ctx, |ui: &mut Ui| {
            ui.multiply_opacity(opacity);
            frame
                .show(ui, |ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0 * g;
                        if let Some(icon) = toast.icon {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(ICON_SIZE), Sense::hover());
                            icon.paint(ui.painter(), rect, c.accent_bg);
                        }
                        let label = ui.label(toast.title.as_str());
                        let title = toast.title.clone();
                        label.widget_info(|| WidgetInfo::labeled(Role::Alert, true, &title));
                        if toast.undo && ui.add(Button::new(tokens, "Undo")).clicked() {
                            event = Some(ToastEvent::Undo(toast.id));
                        }
                        if ui
                            .add(Button::icon(tokens, Icon::Close, "Dismiss"))
                            .clicked()
                        {
                            event = Some(ToastEvent::Dismissed(toast.id));
                        }
                    });
                })
                .response
        });
        let held = ctx
            .pointer_hover_pos()
            .is_some_and(|pos| shown.response.rect.contains(pos));
        self.held = held;
        if held {
            self.shown_at = Some(now);
            if !held_before {
                ctx.request_repaint();
            }
        } else if event.is_none() {
            if left <= 0.0 {
                event = Some(ToastEvent::Dismissed(toast.id));
            } else if left <= FADE_SECONDS {
                // Fading: a frame about every 16 ms until it is gone (a timed repaint, so a
                // test harness counts the UI as settled between them).
                let left = Duration::try_from_secs_f64(left).unwrap_or(FADE_FRAME);
                ctx.request_repaint_after(FADE_FRAME.min(left));
            } else {
                let wait = Duration::try_from_secs_f64(left - FADE_SECONDS)
                    .unwrap_or(Duration::from_secs_f64(DEFAULT_SECONDS));
                ctx.request_repaint_after(wait);
            }
        }
        if event.is_some() {
            self.pop();
            ctx.request_repaint();
        }
        event
    }
}

/// The opacity of a toast with `left` seconds to go: fully shown until the last
/// [`FADE_SECONDS`], then easing out to nothing.
pub fn fade(left: f64) -> f32 {
    let t = (left / FADE_SECONDS).clamp(0.0, 1.0) as f32;
    // Smoothstep: starts and ends gently.
    t * t * (3.0 - 2.0 * t)
}
