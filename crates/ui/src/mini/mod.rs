//! The mini picker window (docs/ux-guidelines.md §3): a compact Pick, 360 × 556, with its own
//! header (Adjust and Palettes tabs, title, menu and close).
//!
//! Stub: the app opens it as its own viewport for `app.open { tool: "pick-mini" }` and calls
//! [`show`] each frame with the window's whole area. Its keys resolve in the `pick` context.
//! The mini picker story fills the two tabs.

use egui::{Align, Layout, Rect, Ui, UiBuilder, Vec2};
use shade_ui_kit::widgets::{ButtonLayout, HeaderBar, Segmented, WindowButton, headerbar};

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// The window's size in points.
pub const SIZE: Vec2 = Vec2::new(360.0, 556.0);

/// The tabs, in order.
pub const TABS: &[&str] = &["Adjust", "Palettes"];

/// The mini picker's view state.
#[derive(Debug, Clone, Default)]
pub struct MiniState {
    /// The open tab.
    pub tab: usize,
}

/// Draws the mini picker over `rect`. Returns the window button clicked, if any.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    state: &mut MiniState,
    layout: &ButtonLayout,
) -> Option<WindowButton> {
    let t = cx.tokens;
    ui.painter().rect_filled(rect, 0.0, t.colors.window_bg);
    let header_h = headerbar::metrics(&t).height;
    let mut header = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                rect.min,
                Vec2::new(rect.width(), header_h),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    let out = HeaderBar::new(&t, "").button_layout(layout.clone()).show(
        &mut header,
        |ui| {
            let _ = ui.add(Segmented::new(&t, "shade-mini-tabs", &mut state.tab, TABS));
        },
        |_| {},
    );
    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, header_h), rect.max);
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(body.shrink(t.spacing.panel))
            .layout(Layout::top_down(Align::Min)),
    );
    let text = match state.tab {
        1 => "Mini picker: Palettes",
        _ => "Mini picker: Adjust",
    };
    placeholder(&mut inner, cx, text);
    out.window
}
