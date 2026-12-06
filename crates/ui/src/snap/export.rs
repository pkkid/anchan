//! The Copy split button in the header: Copy runs `snap.copy`; the arrow opens the Export
//! popover with the format and scale of Save as, then Copy image, Copy as file, Save,
//! Save as, Upload with command and Open with.
//!
//! [`SaveAs`] is the "Save as" flow (the file chooser, then `snap.export`, then the "Replace
//! file?" dialog when the file exists). The close dialog uses it too.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use anchan_core::ErrorCode;
use anchan_engine::CmdError;
use anchan_ui_kit::tokens::{label_style, title_large_style};
use anchan_ui_kit::widgets::{AlertDialog, Appearance, Button, Icon, Segmented, menu};
use egui::{
    Align, CornerRadius, Layout, Popup, PopupCloseBehavior, PopupKind, Pos2, RectAlign, Response,
    RichText, Role, Sense, TextStyle, Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};

use crate::dispatch::{Cx, Run, Ticket};

/// The formats of Save as: the `snap.export` value and the label.
pub const FORMATS: [(&str, &str); 3] = [("png", "PNG"), ("jpeg", "JPEG"), ("webp", "WebP")];

/// The scales of Save as: the `snap.export` value and the label.
pub const SCALES: [(f64, &str); 3] = [(0.5, "0.5×"), (1.0, "1×"), (2.0, "2×")];

/// The accessible name of the arrow that opens the popover.
pub const ARROW_LABEL: &str = "Export options";

/// The file extensions `snap.export` reads a format from.
const KNOWN_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// The Export popover's view state.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportState {
    /// The popover is open.
    pub open: bool,
    /// The chosen format, an index into [`FORMATS`].
    pub format: usize,
    /// The chosen scale, an index into [`SCALES`].
    pub scale: usize,
    /// Save as in flight.
    pub save_as: SaveAs,
    /// A `snap.copy` in flight, whether it copies a file, and the [`fingerprint`] it started on.
    copying: Option<(Ticket, bool, Option<u64>)>,
    /// A `snap.open_with` in flight.
    opening_with: Option<Ticket>,
    /// The [`fingerprint`] of the document when it was last copied.
    pub copied: Option<u64>,
}

impl Default for ExportState {
    fn default() -> ExportState {
        ExportState {
            open: false,
            format: 0,
            scale: 1,
            save_as: SaveAs::default(),
            copying: None,
            opening_with: None,
            copied: None,
        }
    }
}

/// What a popover item asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Copy { as_file: bool },
    Save,
    SaveAs,
    Upload,
    OpenWith,
}

/// Draws the Copy split button (right to left: the arrow, then Copy) and its popover, and
/// collects the results of the commands it queued.
pub fn header(ui: &mut Ui, cx: &mut Cx, state: &mut ExportState) {
    poll(ui, cx, state);
    let t = cx.tokens;
    let arrow = ui.add(Button::icon(&t, Icon::ChevronDown, ARROW_LABEL));
    let copy = ui.add(Button::new(&t, "Copy").with_icon(Icon::Copy).accent());
    if copy.clicked() {
        start_copy(cx, state, false);
    }
    if arrow.clicked() {
        state.open = !state.open;
    }
    if let Some(action) = popover(ui, cx, state, &arrow) {
        state.open = false;
        match action {
            Action::Copy { as_file } => start_copy(cx, state, as_file),
            Action::Save => save(cx),
            Action::SaveAs => {
                let (format, _) = FORMATS[state.format.min(FORMATS.len() - 1)];
                let (scale, _) = SCALES[state.scale.min(SCALES.len() - 1)];
                state.save_as.start(cx, format, scale);
            }
            Action::Upload => upload(cx),
            Action::OpenWith => {
                if let Run::Started(ticket) = cx.run("snap.open_with", json!({})) {
                    state.opening_with = Some(ticket);
                }
            }
        }
    }
}

/// Shows the popover below `arrow` while it is open. Returns the item clicked.
fn popover(ui: &mut Ui, cx: &mut Cx, state: &mut ExportState, arrow: &Response) -> Option<Action> {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let c = t.colors;
    let can_upload = cx
        .session()
        .settings()
        .get("snap.upload_command")
        .ok()
        .and_then(|v| v.as_str().map(|s| !s.trim().is_empty()))
        .unwrap_or(false);
    let mut open = state.open;
    let mut action = None;
    let (format, scale) = (&mut state.format, &mut state.scale);
    Popup::from_response(arrow)
        .id(ui.scope_id().with("anchan-snap-export"))
        .open_bool(&mut open)
        .kind(PopupKind::Menu)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(RectAlign::BOTTOM_END)
        .gap(g)
        .frame(menu::frame(&t))
        .layout(Layout::top_down_justified(Align::Min))
        .show(|ui| {
            ui.set_width(72.0 * g);
            ui.spacing_mut().item_spacing.y = 0.0;
            let pad = 3.0 * g;
            ui.add_space(g);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let r = ui.label(
                    RichText::new("Export")
                        .text_style(title_large_style())
                        .color(c.fg),
                );
                r.widget_info(|| WidgetInfo::labeled(Role::Heading, true, "Export"));
            });
            for (title, labels, chosen, salt) in [
                ("FORMAT", &FORMATS.map(|f| f.1)[..], format, "format"),
                ("SCALE", &SCALES.map(|s| s.1)[..], scale, "scale"),
            ] {
                ui.add_space(2.0 * g);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(
                        RichText::new(title)
                            .text_style(label_style())
                            .color(c.fg_dim),
                    );
                });
                ui.add_space(g);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.set_max_width(ui.available_width() - pad);
                    let _ = ui.add(
                        Segmented::new(&t, ("anchan-snap-export", salt), chosen, labels).expand(),
                    );
                });
            }
            ui.add_space(2.0 * g);
            separator(ui, &t);
            for (label, item_action) in [
                ("Copy image", Action::Copy { as_file: false }),
                ("Copy as file", Action::Copy { as_file: true }),
                ("Save", Action::Save),
                ("Save as…", Action::SaveAs),
            ] {
                if item(ui, &t, label).clicked() {
                    action = Some(item_action);
                }
            }
            separator(ui, &t);
            let upload = ui.add_enabled_ui(can_upload, |ui| item(ui, &t, "Upload with command…"));
            if upload.inner.clicked() {
                action = Some(Action::Upload);
            }
            if item(ui, &t, "Open with…").clicked() {
                action = Some(Action::OpenWith);
            }
        });
    state.open = open;
    action
}

/// A popover item: a 32 px row with a hover fill.
fn item(ui: &mut Ui, t: &anchan_ui_kit::Tokens, label: &str) -> Response {
    let m = menu::metrics(t);
    let c = &t.colors;
    let enabled = ui.is_enabled();
    let fg = if enabled {
        c.fg
    } else {
        c.fg.gamma_multiply(0.5)
    };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), TextStyle::Body.resolve(ui.style()), fg);
    let response = ui.allocate_response(Vec2::new(ui.available_width(), m.item), Sense::click());
    let text = label.to_string();
    response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, &text));
    let rect = response.rect;
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same(m.item_radius);
        if response.is_pointer_button_down_on() {
            painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.16));
        } else if response.hovered() || response.has_focus() {
            painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.07));
        }
        let pos = Pos2::new(
            rect.min.x + m.item_padding_x,
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, fg);
    }
    response
}

/// A thin line between groups.
fn separator(ui: &mut Ui, t: &anchan_ui_kit::Tokens) {
    let g = t.spacing.grid;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 2.0 * g + 1.0),
        Sense::hover(),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0, t.colors.border),
    );
}

/// Collects the results of the queued copy, Open with and Save as.
pub(crate) fn poll(ui: &Ui, cx: &mut Cx, state: &mut ExportState) {
    if let Some((ticket, as_file, started)) = state.copying
        && let Some(result) = cx.finished(ticket)
    {
        state.copying = None;
        if result.is_ok() {
            copied(cx, state, as_file, started);
        }
    }
    if let Some(ticket) = state.opening_with
        && cx.finished(ticket).is_some()
    {
        state.opening_with = None;
    }
    let _ = state.save_as.poll(ui, cx);
}

/// Runs `snap.copy`, as a file when `as_file`.
pub(crate) fn start_copy(cx: &mut Cx, state: &mut ExportState, as_file: bool) {
    if state.copying.is_some() {
        return;
    }
    let params = if as_file {
        json!({ "as_file": true })
    } else {
        json!({})
    };
    let started = fingerprint(cx);
    match cx.run("snap.copy", params) {
        Run::Started(ticket) => state.copying = Some((ticket, as_file, started)),
        Run::Done(_) => copied(cx, state, as_file, started),
        Run::Failed(_) => {}
    }
}

/// A copy went through: say so, and remember what was copied for the close dialog. The copy
/// ran a frame after it started, so an edit in between leaves it unknown (the dialog asks).
fn copied(cx: &mut Cx, state: &mut ExportState, as_file: bool, started: Option<u64>) {
    let now = fingerprint(cx);
    state.copied = if now == started { now } else { None };
    let message = if as_file { "Copied as file" } else { "Copied" };
    cx.toast_icon(Icon::Check, message);
}

/// Runs `snap.save` and names the file it wrote.
pub(crate) fn save(cx: &mut Cx) {
    if let Run::Done(v) = cx.run("snap.save", json!({})) {
        cx.toast(saved_message(&v));
    }
}

/// Runs `snap.upload`; its output is on the clipboard when it printed any.
fn upload(cx: &mut Cx) {
    if let Run::Done(v) = cx.run("snap.upload", json!({})) {
        let copied = v.get("copied").and_then(Value::as_bool).unwrap_or(false);
        cx.toast(if copied {
            "Uploaded, output copied"
        } else {
            "Uploaded"
        });
    }
}

/// "Saved <file name>" from a `snap.save` or `snap.export` result.
fn saved_message(result: &Value) -> String {
    let name = result
        .get("saved")
        .and_then(|s| s.get("path"))
        .and_then(Value::as_str)
        .and_then(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned());
    match name {
        Some(name) => format!("Saved {name}"),
        None => "Saved".into(),
    }
}

/// A hash of the open document's pixels and edits (not its selection), to tell whether it
/// changed since it was copied. `None` with no document.
pub fn fingerprint(cx: &Cx) -> Option<u64> {
    let snap = cx.session().snap();
    let doc = snap.document()?;
    let mut state = snap.to_json();
    if let Some(map) = state.as_object_mut() {
        for key in ["selection", "dirty", "path", "format"] {
            map.remove(key);
        }
    }
    let mut hasher = DefaultHasher::new();
    state.to_string().hash(&mut hasher);
    doc.source().image().pixels().hash(&mut hasher);
    Some(hasher.finish())
}

/// The `app.choose_file` params of Save as, suggesting the document's name in `format`.
pub fn save_dialog(cx: &Cx, format: &str) -> Value {
    let stem = cx
        .session()
        .snap()
        .path()
        .and_then(|p| p.file_stem())
        .map_or_else(|| "Screenshot".into(), |s| s.to_string_lossy().into_owned());
    let ext = if format == "jpeg" { "jpg" } else { format };
    json!({
        "mode": "save",
        "title": "Save image",
        "filters": [{
            "name": "Images",
            "patterns": ["*.png", "*.jpg", "*.jpeg", "*.webp"],
        }],
        "suggested_name": format!("{stem}.{ext}"),
    })
}

/// The `snap.export` params for `path`. A known extension names the format (so a name typed
/// in the chooser wins); any other path is written in `format`.
pub fn export_params(path: &str, format: &str, scale: f64, confirm: bool) -> Value {
    let mut params = json!({ "path": path, "scale": scale });
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    if !ext.is_some_and(|e| KNOWN_EXTENSIONS.contains(&e.as_str())) {
        params["format"] = json!(format);
    }
    if confirm {
        params["confirm"] = json!(true);
    }
    params
}

/// How a [`SaveAs`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// The document was written.
    Done,
    /// The chooser or the replace dialog was dismissed, or the write failed (toasted).
    Not,
}

/// The pending write of a Save as.
#[derive(Debug, Clone, PartialEq)]
struct Write {
    path: String,
    format: String,
    scale: f64,
}

/// The Save as flow: `app.choose_file`, then `snap.export`, asking before it replaces a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveAs {
    /// The chooser in flight, and the format and scale to write.
    choosing: Option<(Ticket, String, f64)>,
    /// The file exists: the "Replace file?" dialog is open.
    replace: Option<Write>,
}

impl SaveAs {
    /// Whether the flow is running (the chooser or the replace dialog is up).
    pub fn busy(&self) -> bool {
        self.choosing.is_some() || self.replace.is_some()
    }

    /// Opens the file chooser. Returns how it ended when it ended at once.
    pub fn start(&mut self, cx: &mut Cx, format: &str, scale: f64) -> Option<Saved> {
        if self.busy() {
            return None;
        }
        match cx.run("app.choose_file", save_dialog(cx, format)) {
            Run::Started(ticket) => {
                self.choosing = Some((ticket, format.to_string(), scale));
                None
            }
            Run::Done(v) => self.chosen(cx, Ok(v), format.to_string(), scale),
            Run::Failed(_) => Some(Saved::Not),
        }
    }

    /// Collects the chooser's answer and draws the replace dialog. Returns how the flow ended,
    /// on the frame it ends.
    pub fn poll(&mut self, ui: &Ui, cx: &mut Cx) -> Option<Saved> {
        if let Some((ticket, format, scale)) = self.choosing.clone()
            && let Some(result) = cx.finished(ticket)
        {
            self.choosing = None;
            return self.chosen(cx, result, format, scale);
        }
        let write = self.replace.clone()?;
        let file = Path::new(&write.path)
            .file_name()
            .map_or_else(|| write.path.clone(), |f| f.to_string_lossy().into_owned());
        let dialog = AlertDialog::new("anchan-snap-replace", format!("Replace {file}?"))
            .body("A file with this name already exists. Replacing it overwrites its contents.")
            .response("cancel", "Cancel", Appearance::Default)
            .response("replace", "Replace", Appearance::Destructive)
            .default_response("cancel")
            .close_response("cancel");
        let choice = dialog.show(&cx.tokens, ui.ctx())?;
        self.replace = None;
        if choice == "replace" {
            Some(self.write(cx, write, true))
        } else {
            Some(Saved::Not)
        }
    }

    /// The chooser answered: writes to the chosen path, or ends the flow on a cancel.
    /// `None` while the replace dialog asks.
    fn chosen(
        &mut self,
        cx: &mut Cx,
        result: Result<Value, CmdError>,
        format: String,
        scale: f64,
    ) -> Option<Saved> {
        let path = result
            .ok()
            .and_then(|v| v.get("path").and_then(Value::as_str).map(str::to_owned));
        let Some(path) = path else {
            return Some(Saved::Not);
        };
        let write = Write {
            path,
            format,
            scale,
        };
        match self.write(cx, write, false) {
            Saved::Not if self.replace.is_some() => None,
            done => Some(done),
        }
    }

    /// Runs `snap.export`; a file that exists opens the replace dialog unless `confirm`.
    fn write(&mut self, cx: &mut Cx, write: Write, confirm: bool) -> Saved {
        let params = export_params(&write.path, &write.format, write.scale, confirm);
        match cx.run_asking("snap.export", params) {
            Run::Done(v) => {
                cx.toast(saved_message(&v));
                Saved::Done
            }
            Run::Failed(e) if e.code == ErrorCode::NeedsConfirm && !confirm => {
                self.replace = Some(write);
                Saved::Not
            }
            _ => Saved::Not,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_extension_names_the_format() {
        let p = export_params("/t/a.JPG", "png", 2.0, false);
        assert_eq!(p, json!({ "path": "/t/a.JPG", "scale": 2.0 }));
        let p = export_params("/t/a", "webp", 1.0, true);
        assert_eq!(
            p,
            json!({ "path": "/t/a", "scale": 1.0, "format": "webp", "confirm": true })
        );
    }

    #[test]
    fn saved_names_the_file() {
        let v = json!({ "saved": { "path": "/x/Shot.png" } });
        assert_eq!(saved_message(&v), "Saved Shot.png");
        assert_eq!(saved_message(&json!({})), "Saved");
    }
}
