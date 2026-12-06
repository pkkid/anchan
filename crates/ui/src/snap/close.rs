//! Closing Snap with unsaved work: per `snap.close_behaviour`, Ask shows "Keep this
//! screenshot?" (Copy and close, Discard, Save as) with the safe default; Copy and close; or
//! Close.
//!
//! The app asks [`request`] when the window's close button or the compositor closes the Snap
//! window. It answers at once (close now, or not) and, when it has to ask or copy first, sets
//! [`CloseState`] going; [`show`] runs every frame and [`take_done`] tells the app when the
//! window may close after all.
//!
//! Every way out ends the document with `snap.new` (one undo step), so a window opened later
//! starts on the start screen. "Unsaved" means dirty and not copied since the last change.
//! Esc, or dismissing the file chooser of Save as, keeps the window open.

use anchan_ui_kit::tokens::title_large_style;
use anchan_ui_kit::widgets::{Button, dialog};
use egui::{
    Align, Align2, Area, CornerRadius, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Order,
    RichText, Role, Stroke, Ui, Vec2, WidgetInfo,
};
use serde_json::json;

use super::export::{ExportState, SaveAs, Saved, fingerprint};
use crate::dispatch::{Cx, Run, Ticket};

/// The dialog's heading.
pub const HEADING: &str = "Keep this screenshot?";

/// The dialog's body.
pub const BODY: &str =
    "It is not copied or saved yet. You can change what closing does in Preferences.";

/// The close dialog's view state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloseState {
    /// The "Keep this screenshot?" dialog is open.
    pub asking: bool,
    /// "Always copy and close" is ticked.
    pub always: bool,
    /// The `snap.copy` of Copy and close in flight, and the [`fingerprint`] it started on.
    copying: Option<(Ticket, Option<u64>)>,
    /// Save as from the dialog.
    save_as: SaveAs,
    /// The work is safe: the window may close.
    done: bool,
}

impl CloseState {
    /// Whether a close is under way (the dialog, a copy or Save as).
    pub fn busy(&self) -> bool {
        self.asking || self.copying.is_some() || self.save_as.busy()
    }
}

/// The close button was pressed. Returns true when the window may close now; otherwise the
/// dialog or a copy is under way and [`take_done`] reports when it may.
pub fn request(cx: &mut Cx, state: &mut CloseState, export: &ExportState) -> bool {
    if cx.session().snap().document().is_none() {
        return true;
    }
    if state.busy() {
        return false;
    }
    let behaviour = cx
        .session()
        .settings()
        .get("snap.close_behaviour")
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "ask".into());
    match behaviour.as_str() {
        "close" => {
            discard(cx);
            true
        }
        "copy-close" => copy_and_close(cx, state),
        _ => {
            if unsaved(cx, export) {
                state.asking = true;
                state.always = false;
                false
            } else {
                discard(cx);
                true
            }
        }
    }
}

/// Whether the window may close now that the dialog or copy finished. Reports it once.
pub fn take_done(state: &mut CloseState) -> bool {
    std::mem::take(&mut state.done)
}

/// Whether the document has changes that are neither saved nor copied.
fn unsaved(cx: &Cx, export: &ExportState) -> bool {
    cx.session().snap().dirty() && (export.copied.is_none() || export.copied != fingerprint(cx))
}

/// Ends the document, if one is open.
fn discard(cx: &mut Cx) {
    if cx.session().snap().document().is_some() {
        let _ = cx.run("snap.new", json!({}));
    }
}

/// Copies the image; the window closes once the copy went through.
fn copy_and_close(cx: &mut Cx, state: &mut CloseState) -> bool {
    let started = fingerprint(cx);
    match cx.run("snap.copy", json!({})) {
        Run::Started(ticket) => {
            state.copying = Some((ticket, started));
            false
        }
        Run::Done(_) => {
            discard(cx);
            true
        }
        Run::Failed(_) => false,
    }
}

/// Collects the copy or Save as of a close, and draws the dialog while it is open.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut CloseState) {
    if let Some((ticket, started)) = state.copying
        && let Some(result) = cx.finished(ticket)
    {
        state.copying = None;
        // A failed copy is toasted and the window stays open, and so does a document that
        // changed (an edit, paste or drop) after the copy started: the clipboard lacks it.
        if result.is_ok() && fingerprint(cx) == started {
            finish(cx, state);
        }
    }
    if let Some(ended) = state.save_as.poll(ui, cx) {
        save_as_ended(cx, state, ended);
    }
    if !state.asking {
        return;
    }
    let Some(choice) = dialog_ui(ui, cx, state) else {
        return;
    };
    state.asking = false;
    match choice {
        Choice::CopyAndClose => {
            if state.always {
                let _ = cx.run(
                    "settings.set",
                    json!({ "key": "snap.close_behaviour", "value": "copy-close" }),
                );
            }
            if copy_and_close(cx, state) {
                state.done = true;
            }
        }
        Choice::Discard => finish(cx, state),
        Choice::SaveAs => {
            if let Some(ended) = state.save_as.start(cx, "png", 1.0) {
                save_as_ended(cx, state, ended);
            }
        }
        Choice::Cancel => {}
    }
}

/// The work is safe or let go: ends the document and lets the window close.
fn finish(cx: &mut Cx, state: &mut CloseState) {
    discard(cx);
    state.done = true;
}

/// Save as from the dialog ended: a written file closes the window; otherwise the work is
/// still unsaved, so the question comes back.
fn save_as_ended(cx: &mut Cx, state: &mut CloseState, ended: Saved) {
    match ended {
        Saved::Done => finish(cx, state),
        Saved::Not => state.asking = true,
    }
}

/// A button of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    CopyAndClose,
    Discard,
    SaveAs,
    /// Esc: keep the window open.
    Cancel,
}

/// Draws "Keep this screenshot?" over the window. Copy and close is the default (focused on
/// open, so Enter picks it); Esc cancels the close. Returns the choice on the frame it is made.
fn dialog_ui(ui: &Ui, cx: &mut Cx, state: &mut CloseState) -> Option<Choice> {
    let ctx = ui.ctx().clone();
    let t = cx.tokens;
    let c = t.colors;
    let g = t.spacing.grid;
    let m = dialog::metrics(&t);
    let id = Id::unique("anchan-snap-close");
    // Focus the default on the first frame the dialog shows.
    let shown_key = id.with("shown-pass");
    let pass = ctx.cumulative_pass_nr();
    let last = ctx.data(|d| d.get_temp::<u64>(shown_key));
    let first_frame = !matches!(last, Some(p) if p + 1 >= pass);
    ctx.data_mut(|d| d.insert_temp(shown_key, pass));

    let frame = Frame::new()
        .fill(c.popover_bg)
        .corner_radius(CornerRadius::same(m.radius))
        .shadow(t.shadows.large)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::same(m.padding as i8));
    let area = Area::new(id)
        .order(Order::Foreground)
        .kind(egui::UiKind::Modal)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO);
    let mut choice = None;
    let modal = Modal::new(id)
        .area(area)
        .frame(frame)
        .backdrop_color(c.shadow)
        .show(&ctx, |ui: &mut Ui| {
            let width = m.width - 2.0 * m.padding;
            ui.set_width(width);
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0 * g;
                let heading = ui.label(
                    RichText::new(HEADING)
                        .text_style(title_large_style())
                        .color(c.fg),
                );
                heading.widget_info(|| WidgetInfo::labeled(Role::Heading, true, HEADING));
                ui.label(RichText::new(BODY).color(c.fg_dim));
                ui.add_space(g);
                ui.spacing_mut().item_spacing.y = 2.0 * g;
                let copy = ui.add(Button::new(&t, "Copy and close").accent().min_width(width));
                if first_frame {
                    copy.request_focus();
                }
                if copy.clicked() {
                    choice = Some(Choice::CopyAndClose);
                }
                let half = ((width - 2.0 * g) / 2.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0 * g;
                    if ui
                        .add(Button::new(&t, "Discard").destructive().min_width(half))
                        .clicked()
                    {
                        choice = Some(Choice::Discard);
                    }
                    if ui
                        .add(Button::new(&t, "Save as…").min_width(half))
                        .clicked()
                    {
                        choice = Some(Choice::SaveAs);
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.checkbox(
                        &mut state.always,
                        RichText::new("Always copy and close").color(c.fg_dim),
                    );
                });
            });
        });
    if choice.is_none() && modal.is_top_modal && !modal.any_popup_open {
        let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if esc {
            choice = Some(Choice::Cancel);
        }
    }
    if choice.is_some() {
        ctx.data_mut(|d| d.remove::<u64>(shown_key));
    }
    choice
}
