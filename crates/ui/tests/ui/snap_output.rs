//! The Copy split button, its Export popover and the close dialog: every output goes through
//! its command on a Fixture session (clipboard, file chooser and launcher are fakes), and an
//! unsaved image never goes away without the dialog while `snap.close_behaviour` is Ask.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use anchan_engine::{ClipboardData, Fixture, Platform, Session, Tool};
use anchan_ui::snap::close::HEADING;
use anchan_ui::snap::export::ARROW_LABEL;
use anchan_ui::{AnchanApp, Window};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::widgets::Icon;
use anchan_ui_kit::{Scheme, assert_snapshot};
use egui::{Key, Modifiers, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::snap_support::{TempPng, click_frames, root_commands, run, setting};
use crate::support::{App, WIDE, harness, sent};

/// The test image's size.
const W: u32 = 320;
const H: u32 = 200;

/// The app on a Fixture session with `shot.png` (a gradient) open, and its harness.
struct Snap {
    app: App,
    ui: TestUi<'static>,
    fx: Fixture,
    /// `shot.png`, in a folder of its own.
    png: TempPng,
}

impl Snap {
    /// The image open and clean.
    fn clean() -> Snap {
        let png = TempPng::gradient("shot.png", W, H);
        let fx = Fixture::new();
        let session = Session::new()
            .unwrap()
            .with_platform(Platform::fixture(&fx));
        let app: App = Rc::new(RefCell::new(AnchanApp::new(session, Tool::Snap).unwrap()));
        run(
            &app,
            "settings.set",
            json!({ "key": "general.style", "value": "dark" }),
        );
        run(&app, "snap.open", json!({ "path": png.path() }));
        let ui = harness(&app, Scheme::Dark, WIDE);
        Snap { app, ui, fx, png }
    }

    /// The image open with an unsaved edit (a red rectangle).
    fn dirty() -> Snap {
        let mut s = Snap::clean();
        s.edit();
        s
    }

    /// Adds an annotation, so the document is dirty.
    fn edit(&mut self) {
        run(
            &self.app,
            "snap.annot.add",
            json!({ "kind": "rect", "geometry": { "rect": { "x": 20, "y": 20, "width": 120, "height": 80 } } }),
        );
        self.ui.run().unwrap();
        assert!(self.app.borrow().session().snap().dirty());
    }

    fn behaviour(&self, value: &str) {
        run(
            &self.app,
            "settings.set",
            json!({ "key": "snap.close_behaviour", "value": value }),
        );
    }

    /// A file `name` beside `shot.png`.
    fn file(&self, name: &str) -> PathBuf {
        self.png.as_path().with_file_name(name)
    }

    /// Clicks `label` and runs a fixed number of frames (a toast keeps animating).
    fn click(&mut self, label: &str) {
        click_frames(&mut self.ui, label);
    }

    /// Runs a fixed number of frames.
    fn frames(&mut self) {
        for _ in 0..8 {
            self.ui.step();
        }
    }

    /// Clicks the window's close button.
    fn close(&mut self) {
        self.click("Close");
    }

    fn open(&self) -> bool {
        self.app.borrow().is_open(Window::Main)
    }

    fn has_document(&self) -> bool {
        self.app.borrow().session().snap().document().is_some()
    }

    fn toast(&self) -> Option<String> {
        self.app
            .borrow()
            .dispatcher()
            .toasts()
            .current()
            .map(|t| t.title.clone())
    }

    fn copied_image(&self) -> bool {
        matches!(self.fx.clipboard(), Some(ClipboardData::Image(_)))
    }

    fn setting(&self, key: &str) -> Value {
        setting(&self.app, key)
    }
}

#[test]
fn export_popover_matches_the_mockup() {
    let mut s = Snap::clean();
    s.click(ARROW_LABEL);
    assert!(s.ui.has("Export"), "the popover is open");
    for item in [
        "PNG",
        "JPEG",
        "WebP",
        "0.5×",
        "1×",
        "2×",
        "Copy image",
        "Copy as file",
        "Save",
        "Save as…",
        "Upload with command…",
        "Open with…",
    ] {
        assert!(s.ui.has(item), "{item}");
    }
    let image = s.ui.render().unwrap();
    assert_snapshot!("snap-export-popover", &image);

    // The arrow closes it again.
    s.click(ARROW_LABEL);
    assert!(!s.ui.has("Copy as file"));
}

#[test]
fn copy_puts_the_image_on_the_clipboard() {
    let mut s = Snap::clean();
    s.click("Copy");
    assert!(sent(&s.app, "snap.copy", Some(json!({}))));
    assert_eq!(s.toast().as_deref(), Some("Copied"));
    let icon = s
        .app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .and_then(|t| t.icon);
    assert_eq!(icon, Some(Icon::Check), "a copy confirms with a check");

    s.click(ARROW_LABEL);
    s.click("Copy as file");
    assert!(sent(&s.app, "snap.copy", Some(json!({ "as_file": true }))));
    assert!(!s.ui.has("Copy as file"), "an item closes the popover");
}

#[test]
fn save_writes_the_open_file() {
    let mut s = Snap::dirty();
    s.click(ARROW_LABEL);
    s.click("Save");
    assert!(sent(&s.app, "snap.save", Some(json!({}))));
    assert_eq!(s.toast().as_deref(), Some("Saved shot.png"));
}

#[test]
fn save_as_writes_the_chosen_format_and_scale() {
    let mut s = Snap::clean();
    let out = s.file("out");
    s.fx.set_chosen_file(Some(out.clone()));
    s.click(ARROW_LABEL);
    s.click("WebP");
    s.click("2×");
    s.click("Save as…");
    let chooser = sent(&s.app, "app.choose_file", None);
    assert!(chooser);
    let request = s.fx.file_requests().pop().unwrap();
    assert_eq!(request.suggested_name.as_deref(), Some("shot.webp"));
    let path = out.to_string_lossy().into_owned();
    assert!(sent(
        &s.app,
        "snap.export",
        Some(json!({ "path": path, "scale": 2.0, "format": "webp" }))
    ));
    assert_eq!(s.toast().as_deref(), Some("Saved out"));
}

#[test]
fn save_as_over_a_file_asks_first() {
    let mut s = Snap::clean();
    let out = s.file("old.png");
    std::fs::write(&out, "old").unwrap();
    s.fx.set_chosen_file(Some(out.clone()));
    s.click(ARROW_LABEL);
    s.click("Save as…");
    assert!(s.ui.has("Replace old.png?"));
    assert_eq!(std::fs::read(&out).unwrap(), b"old");
    assert!(s.toast().is_none(), "needs_confirm is not a failure toast");

    s.click("Cancel");
    assert!(!s.ui.has("Replace old.png?"));
    assert_eq!(std::fs::read(&out).unwrap(), b"old");

    s.click(ARROW_LABEL);
    s.click("Save as…");
    s.click("Replace");
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[1..4], b"PNG");
}

#[test]
fn upload_needs_a_command_and_open_with_asks_the_desktop() {
    let mut s = Snap::clean();
    s.click(ARROW_LABEL);
    assert!(s.ui.has("Copy as file"), "the popover is open");
    let upload = s.ui.harness().get_by_label("Upload with command…");
    assert!(
        upload.accesskit_node().is_disabled(),
        "disabled with no command"
    );
    s.click(ARROW_LABEL);

    run(
        &s.app,
        "settings.set",
        json!({ "key": "snap.upload_command", "value": "upload" }),
    );
    s.fx.set_command_output(Some("https://example.test/a.png\n".into()));
    s.click(ARROW_LABEL);
    s.click("Upload with command…");
    assert!(sent(&s.app, "snap.upload", Some(json!({}))));
    assert_eq!(s.toast().as_deref(), Some("Uploaded, output copied"));

    s.click(ARROW_LABEL);
    s.click("Open with…");
    assert!(sent(&s.app, "snap.open_with", Some(json!({}))));
}

#[test]
fn close_dialog_matches_the_mockup() {
    let mut s = Snap::dirty();
    s.close();
    assert!(s.ui.has(HEADING));
    assert!(s.open(), "the window stays open while it asks");
    let image = s.ui.render().unwrap();
    assert_snapshot!("snap-close-dialog", &image);
}

#[test]
fn ask_discard_ends_the_document_and_closes() {
    let mut s = Snap::dirty();
    s.close();
    s.click("Discard");
    assert!(sent(&s.app, "snap.new", Some(json!({}))));
    assert!(!s.open());
    assert!(!s.has_document());
    // Discard is one undo step.
    run(&s.app, "snap.undo", json!({}));
    assert!(s.has_document());
}

#[test]
fn ask_copy_and_close_copies_first() {
    let mut s = Snap::dirty();
    s.close();
    s.click("Copy and close");
    assert!(s.copied_image());
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("ask"));
}

#[test]
fn ask_copy_and_close_can_become_the_default() {
    let mut s = Snap::dirty();
    s.close();
    s.click("Always copy and close");
    s.click("Copy and close");
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("copy-close"));
}

#[test]
fn ask_enter_picks_copy_and_close() {
    let mut s = Snap::dirty();
    s.close();
    s.ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    s.frames();
    assert!(s.copied_image(), "the safe default copies");
    assert!(!s.open());
}

#[test]
fn ask_save_as_writes_then_closes() {
    let mut s = Snap::dirty();
    let out = s.file("kept.png");
    s.fx.set_chosen_file(Some(out.clone()));
    s.close();
    s.click("Save as…");
    assert!(out.exists());
    assert!(!s.open());
}

#[test]
fn ask_a_dismissed_chooser_asks_again() {
    let mut s = Snap::dirty();
    s.fx.set_chosen_file(None);
    s.close();
    s.click("Save as…");
    assert!(s.open());
    assert!(s.ui.has(HEADING), "back to the question");
    assert!(s.has_document());
}

#[test]
fn ask_escape_keeps_the_window_and_the_image() {
    let mut s = Snap::dirty();
    s.close();
    s.ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    s.frames();
    assert!(!s.ui.has(HEADING));
    assert!(s.open());
    assert!(s.has_document());
    assert!(s.app.borrow().session().snap().dirty());
    assert!(!s.app.borrow().session().quit_requested());
}

#[test]
fn ask_closes_saved_or_copied_work_without_asking() {
    // Clean: closes at once.
    let mut s = Snap::clean();
    s.close();
    assert!(!s.open());

    // Dirty but copied: closes at once.
    let mut s = Snap::dirty();
    s.click("Copy");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(!s.open());

    // Changed after the copy: asks.
    let mut s = Snap::dirty();
    s.click("Copy");
    s.edit();
    s.close();
    assert!(s.ui.has(HEADING));
    assert!(s.open());
}

#[test]
fn copy_close_behaviour_copies_without_asking() {
    let mut s = Snap::dirty();
    s.behaviour("copy-close");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(s.copied_image());
    assert!(!s.open());
}

#[test]
fn close_behaviour_closes_without_asking() {
    let mut s = Snap::dirty();
    s.behaviour("close");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(!s.copied_image());
    assert!(!s.open());
    assert!(!s.has_document());
}

#[test]
fn the_compositor_close_asks_too() {
    let mut s = Snap::dirty();
    s.ui.harness()
        .input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    s.ui.step();
    let commands = root_commands(&mut s.ui);
    assert!(
        commands.contains(&ViewportCommand::CancelClose),
        "{commands:?}"
    );
    s.frames();
    assert!(s.ui.has(HEADING));
    assert!(s.open());
    assert!(s.has_document());
}

#[test]
fn closing_the_tool_by_command_asks_too() {
    let mut s = Snap::dirty();
    s.app.borrow_mut().close_main();
    s.frames();
    assert!(s.ui.has(HEADING));
    assert!(s.open());
}

#[test]
fn an_edit_while_copying_is_not_counted_as_copied() {
    let mut s = Snap::dirty();
    s.ui.get("Copy").unwrap().click();
    s.ui.step();
    // The copy is queued; an edit lands before its result is collected.
    s.edit();
    s.frames();
    s.close();
    assert!(s.ui.has(HEADING), "the edit may not be on the clipboard");
    assert!(s.open());
}

#[test]
fn copy_and_close_keeps_a_document_changed_during_the_copy() {
    let mut s = Snap::dirty();
    s.close();
    s.ui.get("Copy and close").unwrap().click();
    s.ui.step();
    s.edit();
    s.frames();
    assert!(s.open(), "the changed image is not closed away");
    assert!(s.has_document());
    assert!(s.app.borrow().session().snap().dirty());
}

#[test]
fn always_copy_and_close_does_not_stick_after_escape() {
    let mut s = Snap::dirty();
    s.close();
    s.click("Always copy and close");
    s.ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    s.frames();
    s.close();
    s.click("Copy and close");
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("ask"));
}
