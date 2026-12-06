//! Helpers the Snap tests share: an image on disk to open, running a command, reading the
//! document and settings, and pointer input through the harness. Nothing here touches the
//! desktop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anchan_core::{Color, RgbaImage};
use anchan_ui::Run;
use anchan_ui_kit::testing::TestUi;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, ViewportCommand, ViewportId};
use serde_json::Value;

use crate::support::App;

/// A PNG on disk for `snap.open`, in a folder of its own (so its name, which is the window
/// title, is the same on every run), removed with the folder on drop.
pub struct TempPng(PathBuf);

impl TempPng {
    /// `image` as `name`.
    pub fn new(name: &str, image: &RgbaImage) -> TempPng {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("anchan-ui-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        TempPng(path)
    }

    /// A `w` × `h` image of one color.
    pub fn filled(name: &str, w: u32, h: u32, color: Color) -> TempPng {
        TempPng::new(name, &RgbaImage::filled(w, h, color).unwrap())
    }

    /// A `w` × `h` gradient (red across, green down, blue 160), so a misplaced annotation
    /// shows in its pixels.
    pub fn gradient(name: &str, w: u32, h: u32) -> TempPng {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255]);
            }
        }
        TempPng::new(name, &RgbaImage::new(w, h, px).unwrap())
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// The path, as `snap.open` takes it.
    pub fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for TempPng {
    fn drop(&mut self) {
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Runs a command on the app and returns its result; anything but done fails the test.
pub fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// The params of every `id` the app sent, in order.
pub fn sent_params(app: &App, id: &str) -> Vec<Value> {
    app.borrow()
        .dispatcher()
        .sent()
        .filter(|(i, _)| *i == id)
        .map(|(_, p)| p.clone())
        .collect()
}

/// The Snap state, as `snap.inspect` reads it (without sending anything).
pub fn snap_state(app: &App) -> Value {
    app.borrow().session().snap().to_json()
}

/// The annotations of the document, bottom first.
pub fn annotations(app: &App) -> Vec<Value> {
    snap_state(app)["annotations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The setting `key`.
pub fn setting(app: &App, key: &str) -> Value {
    app.borrow().session().settings().get(key).unwrap()
}

/// The rect of the widget labelled `label`.
pub fn rect(ui: &TestUi<'_>, label: &str) -> Rect {
    ui.get(label).unwrap().rect()
}

/// Clicks `label` and runs a fixed number of frames: a toast keeps animating, so the UI does
/// not settle.
pub fn click_frames(ui: &mut TestUi<'_>, label: &str) {
    ui.get(label).unwrap().click();
    for _ in 0..8 {
        ui.step();
    }
}

/// The viewport commands the last frame sent to the main window.
pub fn root_commands(ui: &mut TestUi<'_>) -> Vec<ViewportCommand> {
    ui.harness()
        .output()
        .viewport_output
        .get(&ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default()
}

/// Presses or releases `button` at `at`.
pub fn press(ui: &mut TestUi<'_>, at: Pos2, button: PointerButton, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// A primary drag from `from` to `to` over several frames, then the UI settles.
pub fn drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2) {
    ui.harness().hover_at(from);
    press(ui, from, PointerButton::Primary, true);
    ui.step();
    for k in 1..=6 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 6.0));
        ui.step();
    }
    press(ui, to, PointerButton::Primary, false);
    ui.step();
    ui.run().unwrap();
}
