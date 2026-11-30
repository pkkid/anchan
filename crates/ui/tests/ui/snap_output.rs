//! The Copy split button, its Export popover and the close dialog: every output goes through
//! its command on a Fixture session (clipboard, file chooser and launcher are fakes), and an
//! unsaved image never goes away without the dialog while `snap.close_behaviour` is Ask.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use egui::{Key, Modifiers, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use shade_core::RgbaImage;
use shade_engine::{ClipboardData, Fixture, Platform, Session, Tool};
use shade_ui::snap::close::HEADING;
use shade_ui::snap::export::ARROW_LABEL;
use shade_ui::{Run, ShadeApp, Window};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, harness, sent};

/// The test image's size.
const W: u32 = 320;
const H: u32 = 200;

/// A folder of its own for one test (`shade-M3.19-<tag>-<pid>`), removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("shade-M3.19-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The app on a Fixture session with `shot.png` (a gradient) open, and its harness.
struct Snap {
    app: App,
    ui: TestUi<'static>,
    fx: Fixture,
    dir: TempDir,
}

impl Snap {
    /// The image open and clean.
    fn clean(tag: &str) -> Snap {
        let dir = TempDir::new(tag);
        let path = dir.join("shot.png");
        let mut px = Vec::new();
        for y in 0..H {
            for x in 0..W {
                px.extend_from_slice(&[(x * 255 / W) as u8, (y * 255 / H) as u8, 160, 255]);
            }
        }
        let image = RgbaImage::new(W, H, px).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();

        let fx = Fixture::new();
        let session = Session::new()
            .unwrap()
            .with_platform(Platform::fixture(&fx));
        let app: App = Rc::new(RefCell::new(ShadeApp::new(session, Tool::Snap).unwrap()));
        run(
            &app,
            "settings.set",
            json!({ "key": "general.style", "value": "dark" }),
        );
        run(&app, "snap.open", json!({ "path": path.to_string_lossy() }));
        let ui = harness(&app, Scheme::Dark, WIDE);
        Snap { app, ui, fx, dir }
    }

    /// The image open with an unsaved edit (a red rectangle).
    fn dirty(tag: &str) -> Snap {
        let mut s = Snap::clean(tag);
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

    /// Clicks `label` and runs a fixed number of frames (a toast keeps animating).
    fn click(&mut self, label: &str) {
        self.ui.get(label).unwrap().click();
        self.frames();
    }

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
        self.app.borrow().session().settings().get(key).unwrap()
    }
}

fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

#[test]
fn export_popover_matches_the_mockup() {
    let mut s = Snap::clean("popover");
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
    let mut s = Snap::clean("copy");
    s.click("Copy");
    assert!(sent(&s.app, "snap.copy", Some(json!({}))));
    assert!(s.copied_image());
    assert_eq!(s.toast().as_deref(), Some("Copied"));

    s.click(ARROW_LABEL);
    s.click("Copy as file");
    assert!(sent(&s.app, "snap.copy", Some(json!({ "as_file": true }))));
    assert!(matches!(s.fx.clipboard(), Some(ClipboardData::Files(_))));
    assert!(!s.ui.has("Copy as file"), "an item closes the popover");
}

#[test]
fn save_writes_the_open_file() {
    let mut s = Snap::dirty("save");
    let before = std::fs::read(s.dir.join("shot.png")).unwrap();
    s.click(ARROW_LABEL);
    s.click("Save");
    assert!(sent(&s.app, "snap.save", Some(json!({}))));
    assert!(!s.app.borrow().session().snap().dirty());
    assert_ne!(std::fs::read(s.dir.join("shot.png")).unwrap(), before);
    assert_eq!(s.toast().as_deref(), Some("Saved shot.png"));
}

#[test]
fn save_as_writes_the_chosen_format_and_scale() {
    let mut s = Snap::clean("save-as");
    let out = s.dir.join("out");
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
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[8..12], b"WEBP");
    assert_eq!(s.toast().as_deref(), Some("Saved out"));
}

#[test]
fn save_as_over_a_file_asks_first() {
    let mut s = Snap::clean("replace");
    let out = s.dir.join("old.png");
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
    let mut s = Snap::clean("upload");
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
    assert_eq!(s.fx.commands().len(), 1);
    assert_eq!(s.toast().as_deref(), Some("Uploaded, output copied"));

    s.click(ARROW_LABEL);
    s.click("Open with…");
    assert!(sent(&s.app, "snap.open_with", Some(json!({}))));
    assert_eq!(s.fx.opened().len(), 1);
}

#[test]
fn close_dialog_matches_the_mockup() {
    let mut s = Snap::dirty("dialog");
    s.close();
    assert!(s.ui.has(HEADING));
    assert!(s.open(), "the window stays open while it asks");
    let image = s.ui.render().unwrap();
    assert_snapshot!("snap-close-dialog", &image);
}

#[test]
fn ask_discard_ends_the_document_and_closes() {
    let mut s = Snap::dirty("discard");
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
    let mut s = Snap::dirty("copy-close");
    s.close();
    s.click("Copy and close");
    assert!(s.copied_image());
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("ask"));
}

#[test]
fn ask_copy_and_close_can_become_the_default() {
    let mut s = Snap::dirty("always");
    s.close();
    s.click("Always copy and close");
    s.click("Copy and close");
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("copy-close"));
}

#[test]
fn ask_enter_picks_copy_and_close() {
    let mut s = Snap::dirty("enter");
    s.close();
    s.ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    s.frames();
    assert!(s.copied_image(), "the safe default copies");
    assert!(!s.open());
}

#[test]
fn ask_save_as_writes_then_closes() {
    let mut s = Snap::dirty("ask-save");
    let out = s.dir.join("kept.png");
    s.fx.set_chosen_file(Some(out.clone()));
    s.close();
    s.click("Save as…");
    assert!(out.exists());
    assert!(!s.open());
}

#[test]
fn ask_a_dismissed_chooser_asks_again() {
    let mut s = Snap::dirty("ask-cancel");
    s.fx.set_chosen_file(None);
    s.close();
    s.click("Save as…");
    assert!(s.open());
    assert!(s.ui.has(HEADING), "back to the question");
    assert!(s.has_document());
}

#[test]
fn ask_escape_keeps_the_window_and_the_image() {
    let mut s = Snap::dirty("escape");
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
    let mut s = Snap::clean("ask-clean");
    s.close();
    assert!(!s.open());

    // Dirty but copied: closes at once.
    let mut s = Snap::dirty("ask-copied");
    s.click("Copy");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(!s.open());

    // Changed after the copy: asks.
    let mut s = Snap::dirty("ask-changed");
    s.click("Copy");
    s.edit();
    s.close();
    assert!(s.ui.has(HEADING));
    assert!(s.open());
}

#[test]
fn copy_close_behaviour_copies_without_asking() {
    let mut s = Snap::dirty("behaviour-copy");
    s.behaviour("copy-close");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(s.copied_image());
    assert!(!s.open());
}

#[test]
fn close_behaviour_closes_without_asking() {
    let mut s = Snap::dirty("behaviour-close");
    s.behaviour("close");
    s.close();
    assert!(!s.ui.has(HEADING));
    assert!(!s.copied_image());
    assert!(!s.open());
    assert!(!s.has_document());
}

#[test]
fn the_compositor_close_asks_too() {
    let mut s = Snap::dirty("compositor");
    s.ui.harness()
        .input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    s.ui.step();
    let commands =
        s.ui.harness()
            .output()
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default();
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
    let mut s = Snap::dirty("app-close");
    s.app.borrow_mut().close_main();
    s.frames();
    assert!(s.ui.has(HEADING));
    assert!(s.open());
}

#[test]
fn an_edit_while_copying_is_not_counted_as_copied() {
    let mut s = Snap::dirty("copy-race");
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
    let mut s = Snap::dirty("close-race");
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
    let mut s = Snap::dirty("always-reset");
    s.close();
    s.click("Always copy and close");
    s.ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    s.frames();
    s.close();
    s.click("Copy and close");
    assert!(!s.open());
    assert_eq!(s.setting("snap.close_behaviour"), json!("ask"));
}
