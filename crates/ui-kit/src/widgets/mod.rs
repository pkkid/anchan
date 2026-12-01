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
pub use shade_color::{Model, ModelColor};

use egui::{Color32, CornerRadius, Painter, Rect, Response, Stroke, StrokeKind};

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
