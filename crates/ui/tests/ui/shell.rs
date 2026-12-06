//! The shared shell and the app around it: snapshots in dark, light and narrow, the switcher,
//! failure toasts, keys through the keymap, quitting with the last window, and the rule that
//! the UI crate never reaches the platform, files or color math itself.

use std::path::{Path, PathBuf};

use anchan_engine::{Mode, Tool};
use anchan_ui::Window;
use anchan_ui::shell::{INSPECTOR_WIDTH, NARROW_BELOW, TRAY_HEIGHT};
use anchan_ui_kit::{Scheme, assert_snapshot};
use egui::{Key, Modifiers};
use serde_json::json;

use crate::support::{NARROW, WIDE, app, harness, mini_app, pick_hex, sent};

#[test]
fn shell_snapshots_match_in_dark_light_and_narrow() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let app = app(scheme, Tool::Pick);
        let mut ui = harness(&app, scheme, WIDE);
        assert_eq!(app.borrow().tokens().scheme, scheme);
        let image = ui.render().unwrap();
        assert_snapshot!(&format!("shell-{}", scheme.name()), &image);
    }
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, NARROW);
    let image = ui.render().unwrap();
    assert_snapshot!("shell-narrow", &image);
}

#[test]
fn wide_layout_has_every_slot_and_narrow_hides_the_inspector() {
    const {
        assert!(WIDE.x >= NARROW_BELOW && NARROW.x < NARROW_BELOW);
        assert!(INSPECTOR_WIDTH == 340.0 && TRAY_HEIGHT == 64.0);
    }
    let app = app(Scheme::Dark, Tool::Pick);
    let ui = harness(&app, Scheme::Dark, WIDE);
    for label in [
        "Snap",
        "Pick",
        "Ruler",
        "Pick color",
        "Main menu",
        "Tints and shades",
        "Adjust",
        "Formats",
        "Color value",
        "Add current color",
        "Editor",
        "Palettes",
    ] {
        assert!(ui.has(label), "the wide shell shows {label:?}");
    }
    assert!(!ui.has("Mix"), "Mix stays hidden");
    assert!(!ui.has("Inspector"), "no inspector toggle when wide");

    let mut ui = harness(&app, Scheme::Dark, NARROW);
    assert!(!ui.has("Color value"));
    assert!(
        ui.has("No palettes") && !ui.has("Add current color"),
        "the narrow tray shows the active palette only"
    );
    ui.click("Inspector").unwrap();
    assert!(
        ui.has("Color value"),
        "the toggle opens the overlay inspector"
    );
    ui.click("Formats").unwrap();
    assert!(ui.has("Star HEX"), "the Formats tab");
}

#[test]
fn the_switcher_sends_app_open() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Snap").unwrap();
    assert!(sent(&app, "app.open", Some(json!({ "tool": "snap" }))));
    assert_eq!(app.borrow().main_tool(), Some(Tool::Snap));
    assert!(ui.has("Take a screenshot"), "the Snap start screen");

    ui.click("Pick").unwrap();
    assert!(sent(&app, "app.open", Some(json!({ "tool": "pick" }))));
    assert_eq!(app.borrow().main_tool(), Some(Tool::Pick));

    ui.click("Ruler").unwrap();
    assert!(sent(&app, "app.open", Some(json!({ "tool": "ruler" }))));
    assert!(app.borrow().is_open(Window::Ruler));
    assert_eq!(
        app.borrow().main_tool(),
        Some(Tool::Pick),
        "the ruler has its own window"
    );
}

#[test]
fn a_failing_command_shows_a_toast() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // The fixture session has no screen, so the loupe fails with `unsupported`. It can block,
    // so it is queued and runs a frame later.
    ui.click("Pick color").unwrap();
    assert!(sent(&app, "pick.eyedropper", None));
    assert_eq!(
        app.borrow().dispatcher().busy(),
        None,
        "the queued pick ran"
    );
    let title = app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .map(|t| t.title.clone())
        .expect("a toast");
    assert!(title.contains("no screen"), "{title}");
    assert!(ui.has(&title), "the toast is on screen");
}

#[test]
fn keys_reach_the_command_of_the_focused_context() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = pick_hex(&app);
    let _ = app
        .borrow_mut()
        .run("pick.set", json!({ "value": "#ff0000" }));
    assert_eq!(pick_hex(&app), "#FF0000");

    // Ctrl+Z in the Pick editor is pick.undo.
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "pick.undo", None));
    assert_eq!(pick_hex(&app), before);

    // With the palettes library on the stage, Ctrl+Z belongs to palette.undo.
    ui.click("Palettes").unwrap();
    assert!(ui.has("Search palettes"));
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "palette.undo", None));

    // A global key works from any context.
    ui.press_key(Modifiers::CTRL, Key::Q).unwrap();
    assert!(sent(&app, "app.quit", None));
    assert!(app.borrow().quitting());
}

#[test]
fn a_focused_button_keeps_the_window_context() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = pick_hex(&app);
    let _ = app
        .borrow_mut()
        .run("pick.set", json!({ "value": "#00ff00" }));
    ui.get("Pick color").unwrap().focus();
    ui.run().unwrap();
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "pick.undo", None), "not routed to text_input");
    assert_eq!(pick_hex(&app), before);
}

#[test]
fn an_image_paste_reaches_the_paste_key() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // egui-winit turns Ctrl+V with only an image on the clipboard into PasteImage.
    let image = egui::ColorImage::new([1, 1], vec![egui::Color32::RED]);
    ui.harness()
        .event(egui::Event::PasteImage(std::sync::Arc::new(image)));
    ui.run().unwrap();
    assert!(sent(&app, "snap.paste", None));
}

#[test]
fn toasts_and_busy_show_in_the_mini_picker_when_it_is_alone() {
    let app = mini_app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert_eq!(app.borrow().main_mode(), Some(Mode::Mini));
    let _ = app.borrow_mut().run("app.choose_file", json!({}));
    ui.step();
    assert!(
        ui.has("Choose file…"),
        "the busy pill shows outside the shell"
    );
    ui.run().unwrap();
    let title = app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .map(|t| t.title.clone())
        .expect("a toast");
    assert!(ui.has(&title), "the toast shows in the mini picker");
}

#[test]
fn closing_the_last_window_requests_quit() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Close").unwrap();
    assert!(!app.borrow().is_open(Window::Main));
    assert!(app.borrow().session().quit_requested());
    assert!(app.borrow().quitting());
}

#[test]
fn closing_a_mini_window_closes_the_main_window() {
    for tool in [Tool::Pick, Tool::Snap] {
        let app = mini_app(Scheme::Dark, tool);
        let mut ui = harness(&app, Scheme::Dark, WIDE);
        ui.click("Close").unwrap();
        assert!(!app.borrow().is_open(Window::Main), "{tool:?}");
        assert!(app.borrow().session().quit_requested(), "{tool:?}");
    }
}

#[test]
fn window_requests_toast_and_close_tools() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let _ = app.borrow_mut().run("app.open", json!({ "tool": "ruler" }));
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Ruler));
    // ruler.hide pushes CloseTool for the ruler.
    let _ = app.borrow_mut().run("ruler.hide", json!({}));
    ui.run().unwrap();
    assert!(!app.borrow().is_open(Window::Ruler));
    assert!(app.borrow().is_open(Window::Main));
}

/// What `crates/ui/src` may never name: the platform, file access and color math go through
/// commands (docs/architecture.md §3, AGENTS.md rule 2).
const FORBIDDEN: &[&str] = &[
    "anchan_platform",
    "anchan_fs",
    "anchan_color",
    "anchan_render",
    "std::fs",
    "std::process",
    "File::",
    ".platform()",
    "OpenOptions",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_ui_never_calls_the_platform_files_or_color_math() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    assert!(files.len() >= 15, "found the sources: {files:?}");
    let mut problems = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for bad in FORBIDDEN {
                if code.contains(bad) {
                    problems.push(format!("{}:{}: {bad}", file.display(), n + 1));
                }
            }
        }
    }
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    for dep in [
        "anchan-platform",
        "anchan-fs",
        "anchan-color",
        "anchan-render",
    ] {
        if manifest.contains(dep) {
            problems.push(format!("Cargo.toml depends on {dep}"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_command_that_takes_a_screenshot_shows_no_busy_indicator() {
    // The screenshot would catch it.
    for (id, label) in [
        ("pick.loupe.open", "Open loupe…"),
        ("pick.sample", "Pick color…"),
    ] {
        for app in [
            mini_app(Scheme::Dark, Tool::Pick),
            app(Scheme::Dark, Tool::Pick),
        ] {
            let mut ui = harness(&app, Scheme::Dark, WIDE);
            let _ = app.borrow_mut().run(id, json!({}));
            ui.step();
            assert!(app.borrow().dispatcher().busy().is_some(), "{id} is queued");
            assert!(!ui.has(label), "{id}");
        }
    }
}

#[test]
fn the_pick_main_menu_has_show_magnifier() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Main menu").unwrap();
    assert!(ui.has(anchan_ui::pick::SHOW_MAGNIFIER));
    assert!(ui.has("Quit"));
    ui.click(anchan_ui::pick::SHOW_MAGNIFIER).unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "pick.magnifier", "value": false }))
    ));
}
