//! Widgets built on the tokens. Each reports what the user did and changes nothing itself.
//! Every widget takes a [`Tokens`] and reads all of its colors and metrics from it, and every
//! interactive part reports an AccessKit name.
//!
//! - [`button`]: flat, raised, accent and destructive buttons, icon buttons and the [`Icon`]
//!   set.
//! - [`segmented`]: the segmented control.
//! - [`headerbar`]: the header bar with GNOME's button layout.
//! - [`card`]: boxed lists (cards of rows).
//! - [`entry`]: single-line text entries.
//! - [`switch`]: the on/off switch.
//! - [`menu`]: popover menus and the dropdown.
//! - [`toast`]: toasts with an optional leading icon and Undo, fading out at the end.
//! - [`dialog`]: the alert dialog with a safe default.
//! - [`slider`], [`swatch`], [`pill`] and [`checker`]: the color widgets.
//! - [`prefs`]: the preferences dialog, groups and rows (switch, spin, combo, slider and color
//!   button rows).
//! - [`color_button`]: the color button with its palette and hex popover.
//! - [`window`]: the top-level window's rounded shape, outline and resize edges.

pub mod button;
pub mod card;
pub mod checker;
pub mod color_button;
pub mod dialog;
pub mod entry;
pub mod headerbar;
pub mod menu;
pub mod pill;
pub mod prefs;
pub mod segmented;
pub mod slider;
pub mod swatch;
pub mod switch;
pub mod toast;
pub mod window;

pub use button::{Button, ButtonKind, Icon};
pub use card::{Card, Row, Trailing};
pub use color_button::ColorButton;
pub use dialog::{AlertDialog, Appearance};
pub use entry::Entry;
pub use headerbar::{ButtonLayout, HeaderBar, WindowButton};
pub use menu::{Dropdown, Menu, popover};
pub use prefs::{Group, Number, PrefRow, PrefsDialog, PrefsOutput, Slider, SpinEntry};
pub use segmented::Segmented;
pub use switch::Switch;
pub use toast::{Toast, ToastEvent, Toasts};

/// The color model types the color slider takes, so a frontend can name a model without
/// depending on the color crate itself.
pub use anchan_color::{Model, ModelColor};

use egui::{
    Color32, CornerRadius, EventFilter, Frame, Id, Painter, Pos2, Rect, Response, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::tokens::{Scheme, Tokens};

/// Text and icons drawn on an accent or destructive fill. libadwaita draws them white in both
/// styles, which is the dark style's foreground token.
pub fn on_fill(tokens: &Tokens) -> Color32 {
    Tokens::adwaita(Scheme::Dark, tokens.colors.accent_bg)
        .colors
        .fg
}

/// The hover and press overlay for a control at rest: the foreground at libadwaita's flat
/// alphas (7% hover, 16% press).
pub(crate) fn flat_overlay(tokens: &Tokens, response: &Response) -> Option<Color32> {
    if response.is_pointer_button_down_on() {
        Some(tokens.colors.fg.gamma_multiply(0.16))
    } else if response.hovered() {
        Some(tokens.colors.fg.gamma_multiply(0.07))
    } else {
        None
    }
}

/// The fill of a raised control: the foreground at libadwaita's 10% (15% hovered, 30% pressed).
pub(crate) fn raised_fill(tokens: &Tokens, response: &Response) -> Color32 {
    let alpha = if response.is_pointer_button_down_on() {
        0.30
    } else if response.hovered() {
        0.15
    } else {
        0.10
    };
    tokens.colors.fg.gamma_multiply(alpha)
}

/// The frame of everything that floats over a window (popovers, toasts, dialogs):
/// `popover_bg`, `radius` corners, the large shadow and no outline.
pub(crate) fn floating_frame(tokens: &Tokens, radius: u8) -> Frame {
    Frame::new()
        .fill(tokens.colors.popover_bg)
        .corner_radius(CornerRadius::same(radius))
        .shadow(tokens.shadows.large)
        .stroke(Stroke::NONE)
}

/// Paints a round knob (a switch's or a slider's) of `diameter` at `center`, in the on-fill
/// color over the small shadow. Returns its rect and radius, for a focus ring.
pub(crate) fn paint_knob(
    painter: &Painter,
    tokens: &Tokens,
    center: Pos2,
    diameter: f32,
    enabled: bool,
) -> (Rect, CornerRadius) {
    let rect = Rect::from_center_size(center, Vec2::splat(diameter));
    let radius = CornerRadius::same((diameter / 2.0) as u8);
    painter.add(tokens.shadows.small.as_shape(rect, radius));
    painter.circle_filled(
        center,
        diameter / 2.0,
        enabled_color(on_fill(tokens), enabled),
    );
    (rect, radius)
}

/// Keeps focus on `id` when arrow keys are pressed, so the widget can use them: Left and Right
/// always, Up and Down too when `vertical`.
pub(crate) fn lock_arrows(ui: &Ui, id: Id, vertical: bool) {
    ui.memory_mut(|mem| {
        mem.set_focus_lock_filter(
            id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: vertical,
                ..Default::default()
            },
        );
    });
}

/// The keyboard focus ring: 2 px of `accent_fg` at half strength around `rect`, drawn only
/// when `response` has focus.
pub(crate) fn focus_ring(
    painter: &Painter,
    tokens: &Tokens,
    response: &Response,
    rect: Rect,
    radius: CornerRadius,
) {
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, tokens.colors.accent_fg.gamma_multiply(0.5)),
            StrokeKind::Outside,
        );
    }
}

/// Dims a color for a disabled widget.
pub(crate) fn enabled_color(color: Color32, enabled: bool) -> Color32 {
    if enabled {
        color
    } else {
        color.gamma_multiply(0.5)
    }
}
