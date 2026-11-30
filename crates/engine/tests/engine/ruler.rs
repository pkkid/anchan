//! The `ruler.*` commands through `Session::execute`: each change lands in `shade.json` and a
//! new session reads it back, rotate keeps the length, presets set every style field, drags
//! coalesce, and bad params change nothing.
#![cfg(test)]

use std::path::PathBuf;

use serde_json::{Value, json};
use shade_core::ErrorCode;
use shade_engine::{Config, Session, Tool, WindowRequest};
use shade_fs::AppDirs;
use shade_fs::testing::TempDir;

/// A config dir in a temp dir, and sessions opened on it as separate runs of Shade would be.
struct Disk {
    dir: TempDir,
}

impl Disk {
    fn new() -> Disk {
        Disk {
            dir: TempDir::new("m4.2-ruler").unwrap(),
        }
    }

    fn dirs(&self) -> AppDirs {
        AppDirs::new(self.dir.path().join("data"), self.dir.path().join("config"))
    }

    fn open(&self) -> Session {
        Session::new()
            .unwrap()
            .with_config(Config::open_in(&self.dirs()).unwrap())
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("config").join("shade.json")
    }

    /// The `ruler` part of the settings in `shade.json`.
    fn on_disk(&self) -> Value {
        let text = std::fs::read_to_string(self.file()).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        doc["settings"]["ruler"].clone()
    }
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

/// Every ruler setting, read through `settings.get` (not the ruler commands).
fn ruler(s: &mut Session) -> Value {
    let list = run(s, "settings.get", json!({}));
    let mut out = serde_json::Map::new();
    for entry in list["settings"].as_array().unwrap() {
        let key = entry["key"].as_str().unwrap();
        if let Some(field) = key.strip_prefix("ruler.") {
            out.insert(field.to_owned(), entry["value"].clone());
        }
    }
    Value::Object(out)
}

#[test]
fn a_fresh_ruler_is_the_paper_preset() {
    let mut s = Session::new().unwrap();
    assert_eq!(
        ruler(&mut s),
        json!({
            "orientation": "horizontal",
            "length": 600,
            "thickness": 40,
            "preset": "paper",
            "background": "#FFFFFF",
            "foreground": "#000000",
            "opacity": 85,
            "font_size": 11,
            "lock": false,
            "readout": true,
            "blur": false,
            "position": null,
        })
    );
    // Applying Paper to a fresh ruler changes nothing.
    let v = run(&mut s, "ruler.preset.apply", json!({"name": "paper"}));
    assert_eq!(v["ruler"], ruler(&mut s));
    for (field, old) in v["previous"].as_object().unwrap() {
        assert_eq!(v["ruler"][field], *old, "{field}");
    }
}

#[test]
fn each_command_is_saved_and_a_new_session_reads_it_back() {
    let disk = Disk::new();
    let cases: Vec<(&str, Value, Value)> = vec![
        (
            "ruler.rotate",
            json!({}),
            json!({"orientation": "vertical"}),
        ),
        (
            "ruler.orientation.set",
            json!({"value": "horizontal"}),
            json!({"orientation": "horizontal"}),
        ),
        (
            "ruler.length.set",
            json!({"px": 1234}),
            json!({"length": 1234}),
        ),
        (
            "ruler.style.set",
            json!({"background": "rgb(53, 132, 228)", "foreground": "#fff", "opacity": 60,
                   "thickness": 64, "font_size": 14}),
            json!({"background": "#3584E4", "foreground": "#FFFFFF", "opacity": 60,
                   "thickness": 64, "font_size": 14}),
        ),
        (
            "ruler.preset.apply",
            json!({"name": "highlighter"}),
            json!({"preset": "highlighter", "background": "#F6D32D", "foreground": "#1E1E1E",
                   "opacity": 85, "thickness": 40, "font_size": 11}),
        ),
        ("ruler.lock.set", json!({"on": true}), json!({"lock": true})),
        (
            "ruler.readout.set",
            json!({"on": false}),
            json!({"readout": false}),
        ),
        ("ruler.blur.set", json!({"on": true}), json!({"blur": true})),
    ];
    for (id, params, want) in cases {
        let mut s = disk.open();
        let v = run(&mut s, id, params);
        let after = ruler(&mut s);
        assert_eq!(v["ruler"], after, "{id} returns the whole ruler");
        drop(s);
        // A new session, as after a restart, reads the same ruler, from the file.
        let mut again = disk.open();
        assert_eq!(ruler(&mut again), after, "{id} survives a restart");
        let stored = disk.on_disk();
        for (field, value) in want.as_object().unwrap() {
            assert_eq!(after[field], *value, "{id}: {field}");
            assert_eq!(stored[field], *value, "{id}: {field} in shade.json");
        }
    }
}

#[test]
fn rotate_swaps_orientation_and_keeps_length() {
    let mut s = Session::new().unwrap();
    run(&mut s, "ruler.length.set", json!({"px": 900}));
    let v = run(&mut s, "ruler.rotate", Value::Null);
    assert_eq!(v["ruler"]["orientation"], "vertical");
    assert_eq!(v["ruler"]["length"], 900);
    assert_eq!(v["previous"], json!({"orientation": "horizontal"}));
    let v = run(&mut s, "ruler.rotate", json!({}));
    assert_eq!(v["ruler"]["orientation"], "horizontal");
    assert_eq!(v["ruler"]["length"], 900);
    assert_eq!(v["previous"], json!({"orientation": "vertical"}));
}

#[test]
fn every_preset_sets_every_style_field() {
    let style = [
        "background",
        "foreground",
        "opacity",
        "thickness",
        "font_size",
    ];
    let presets = [
        ("paper", "#FFFFFF", "#000000", 85),
        ("ink", "#1E1E1E", "#FFFFFF", 85),
        ("highlighter", "#F6D32D", "#1E1E1E", 85),
        ("glass", "#FFFFFF", "#FFFFFF", 25),
    ];
    for (name, bg, fg, opacity) in presets {
        let mut s = Session::new().unwrap();
        // Start from a style no preset has, so every field must change.
        run(
            &mut s,
            "ruler.style.set",
            json!({"background": "#123456", "foreground": "#654321", "opacity": 3,
                   "thickness": 99, "font_size": 30}),
        );
        let v = run(&mut s, "ruler.preset.apply", json!({ "name": name }));
        let r = &v["ruler"];
        assert_eq!(r["preset"], name);
        assert_eq!(r["background"], bg, "{name}");
        assert_eq!(r["foreground"], fg, "{name}");
        assert_eq!(r["opacity"], opacity, "{name}");
        assert_eq!(r["thickness"], 40, "{name}");
        assert_eq!(r["font_size"], 11, "{name}");
        let previous = v["previous"].as_object().unwrap();
        for field in style {
            assert!(previous.contains_key(field), "{name} sets {field}");
            assert_ne!(previous[field], r[field], "{name} changes {field}");
        }
        assert_eq!(previous["background"], "#123456");
        assert_eq!(previous["preset"], "paper");
        assert_eq!(previous.len(), style.len() + 1);
    }
}

#[test]
fn previous_restores_the_old_values() {
    let mut s = Session::new().unwrap();
    let before = ruler(&mut s);
    let v = run(&mut s, "ruler.preset.apply", json!({"name": "ink"}));
    let mut previous = v["previous"].clone();
    let preset = previous.as_object_mut().unwrap().remove("preset").unwrap();
    run(&mut s, "ruler.style.set", previous);
    run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.preset", "value": preset}),
    );
    assert_eq!(ruler(&mut s), before);

    let v = run(
        &mut s,
        "ruler.orientation.set",
        json!({"value": "vertical"}),
    );
    let old = v["previous"]["orientation"].clone();
    run(&mut s, "ruler.orientation.set", json!({ "value": old }));
    assert_eq!(ruler(&mut s), before);
}

#[test]
fn style_set_changes_only_what_it_is_given_and_not_the_preset() {
    let mut s = Session::new().unwrap();
    run(&mut s, "ruler.preset.apply", json!({"name": "glass"}));
    let v = run(&mut s, "ruler.style.set", json!({"opacity": 50}));
    assert_eq!(v["previous"], json!({"opacity": 25}));
    assert_eq!(v["ruler"]["opacity"], 50);
    assert_eq!(v["ruler"]["background"], "#FFFFFF");
    assert_eq!(v["ruler"]["preset"], "glass");
    let v = run(&mut s, "ruler.style.set", json!({}));
    assert_eq!(v["previous"], json!({}));
}

#[test]
fn a_bad_style_field_changes_nothing() {
    let disk = Disk::new();
    let mut s = disk.open();
    run(&mut s, "ruler.length.set", json!({"px": 700}));
    let before = ruler(&mut s);
    let text = std::fs::read_to_string(disk.file()).unwrap();
    let bad = [
        json!({"background": "#00ff00", "opacity": 101}),
        json!({"background": "not a color", "opacity": 10}),
        json!({"foreground": ""}),
        json!({"thickness": 15}),
        json!({"font_size": 5}),
        json!({"font_size": 49}),
        json!({"opacity": -1}),
        json!({"background": "x".repeat(5000)}),
        json!({"font": 11}),
    ];
    for params in bad {
        assert_eq!(
            fails(&mut s, "ruler.style.set", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
        assert_eq!(ruler(&mut s), before, "{params}");
        assert_eq!(std::fs::read_to_string(disk.file()).unwrap(), text);
    }
}

#[test]
fn other_bad_params_are_rejected() {
    let mut s = Session::new().unwrap();
    let before = ruler(&mut s);
    let cases = [
        ("ruler.length.set", json!({"px": 15})),
        ("ruler.length.set", json!({"px": 16385})),
        ("ruler.length.set", json!({"px": 100.5})),
        ("ruler.length.set", json!({})),
        ("ruler.orientation.set", json!({"value": "diagonal"})),
        ("ruler.orientation.set", json!({})),
        ("ruler.preset.apply", json!({"name": "custom"})),
        ("ruler.lock.set", json!({"on": "yes"})),
        ("ruler.readout.set", json!({"on": 1})),
        ("ruler.blur.set", json!({"on": "yes"})),
        ("ruler.rotate", json!({"by": 90})),
    ];
    for (id, params) in cases {
        assert_eq!(
            fails(&mut s, id, params.clone()),
            ErrorCode::BadParams,
            "{id} {params}"
        );
    }
    assert_eq!(ruler(&mut s), before);
    let v = run(&mut s, "ruler.length.set", json!({"px": 16}));
    assert_eq!(v["ruler"]["length"], 16);
    let v = run(&mut s, "ruler.length.set", json!({"px": 16384}));
    assert_eq!(v["ruler"]["length"], 16384);
}

#[test]
fn a_resize_drag_is_one_change_and_each_step_is_saved() {
    let disk = Disk::new();
    let mut s = disk.open();
    for (px, previous) in [(610, 600), (650, 600), (720, 600)] {
        let v = run(
            &mut s,
            "ruler.length.set",
            json!({"px": px, "coalesce": "end"}),
        );
        assert_eq!(v["previous"], json!({ "length": previous }));
        assert_eq!(v["ruler"]["length"], px);
        assert_eq!(disk.on_disk()["length"], px, "saved at once");
    }
    // A new drag starts from where the last one ended.
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 500, "coalesce": "start"}),
    );
    assert_eq!(v["previous"], json!({"length": 720}));
    // A plain set is its own change.
    let v = run(&mut s, "ruler.length.set", json!({"px": 400}));
    assert_eq!(v["previous"], json!({"length": 500}));
    // Another ruler command between two drag steps with the same key ends the drag.
    run(
        &mut s,
        "ruler.length.set",
        json!({"px": 410, "coalesce": "end"}),
    );
    run(&mut s, "ruler.rotate", json!({}));
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 420, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 410}));
    // A failed step leaves the drag open.
    assert_eq!(
        fails(
            &mut s,
            "ruler.length.set",
            json!({"px": 1, "coalesce": "end"})
        ),
        ErrorCode::BadParams
    );
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 430, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 410}));
    assert_eq!(ruler(&mut disk.open())["length"], 430);
}

#[test]
fn rotate_and_flips_read_what_another_session_saved() {
    let disk = Disk::new();
    let mut one = disk.open();
    let mut two = disk.open();
    // Both sessions read the file before either changed it, as two `shade run` calls might.
    run(&mut one, "ruler.rotate", json!({}));
    let v = run(&mut two, "ruler.rotate", json!({}));
    assert_eq!(v["previous"], json!({"orientation": "vertical"}));
    assert_eq!(v["ruler"]["orientation"], "horizontal");
    run(&mut one, "ruler.lock.set", json!({}));
    let v = run(&mut two, "ruler.lock.set", json!({}));
    assert_eq!(v["ruler"]["lock"], false);
    run(&mut one, "ruler.readout.set", json!({}));
    let v = run(&mut two, "ruler.readout.set", json!({}));
    assert_eq!(v["ruler"]["readout"], true);
    assert_eq!(ruler(&mut disk.open())["orientation"], "horizontal");
}

#[test]
fn a_length_set_elsewhere_during_a_drag_starts_a_new_change() {
    let mut s = Session::new().unwrap();
    run(
        &mut s,
        "ruler.length.set",
        json!({"px": 610, "coalesce": "end"}),
    );
    run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.length", "value": 700}),
    );
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 710, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 700}));
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 720, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 700}));
    // A rejected style change does not end the drag.
    assert_eq!(
        fails(&mut s, "ruler.style.set", json!({"opacity": 500})),
        ErrorCode::BadParams
    );
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 730, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 700}));
}

#[test]
fn lock_readout_and_blur_flip_when_on_is_left_out() {
    let mut s = Session::new().unwrap();
    for (id, field, start) in [
        ("ruler.lock.set", "lock", false),
        ("ruler.readout.set", "readout", true),
        ("ruler.blur.set", "blur", false),
    ] {
        let v = run(&mut s, id, json!({}));
        assert_eq!(v["ruler"][field], !start);
        assert_eq!(v["previous"], json!({ field: start }));
        let v = run(&mut s, id, Value::Null);
        assert_eq!(v["ruler"][field], start);
        let v = run(&mut s, id, json!({ "on": start }));
        assert_eq!(v["ruler"][field], start);
        assert_eq!(v["previous"], json!({ field: start }));
    }
}

#[test]
fn colors_and_position_are_checked_by_settings_set() {
    let mut s = Session::new().unwrap();
    let v = run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.background", "value": "hsl(0, 100%, 50%)"}),
    );
    assert_eq!(v["value"], "#FF0000");
    assert_eq!(v["previous"], "#FFFFFF");
    let v = run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.foreground", "value": "#00000080"}),
    );
    assert_eq!(v["value"], "#00000080");
    let v = run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.position", "value": [-100, 2000]}),
    );
    assert_eq!(v["value"], json!([-100, 2000]));
    assert_eq!(v["previous"], Value::Null);
    let v = run(&mut s, "settings.get", json!({"key": "ruler.position"}));
    assert_eq!(
        v["accepts"],
        json!({"type": "point", "min": -65536, "max": 65536})
    );
    assert_eq!(v["default"], Value::Null);
    assert_eq!(v["is_default"], false);
    run(
        &mut s,
        "settings.set",
        json!({"key": "ruler.position", "value": null}),
    );
    assert_eq!(ruler(&mut s)["position"], Value::Null);
    for value in [
        json!([1]),
        json!([1, 2, 3]),
        json!([0.5, 1]),
        json!([70000, 0]),
        json!("1,2"),
    ] {
        assert_eq!(
            fails(
                &mut s,
                "settings.set",
                json!({"key": "ruler.position", "value": value})
            ),
            ErrorCode::BadParams,
            "{value}"
        );
    }
    let v = run(&mut s, "settings.get", json!({"key": "ruler.background"}));
    assert_eq!(v["accepts"], json!({"type": "color"}));
}

#[test]
fn hand_edited_ruler_values_read_back_cleanly() {
    let disk = Disk::new();
    std::fs::create_dir_all(disk.file().parent().unwrap()).unwrap();
    std::fs::write(
        disk.file(),
        r##"{"settings": {"ruler": {"background": "#abc", "foreground": "purple-ish",
            "opacity": 300, "position": [1, "2"], "orientation": "vertical"}}}"##,
    )
    .unwrap();
    let mut s = disk.open();
    let r = ruler(&mut s);
    assert_eq!(r["background"], "#AABBCC");
    assert_eq!(r["foreground"], "#000000");
    assert_eq!(r["opacity"], 85);
    assert_eq!(r["position"], Value::Null);
    // Rotating a hand-set vertical ruler gives horizontal.
    let v = run(&mut s, "ruler.rotate", json!({}));
    assert_eq!(v["ruler"]["orientation"], "horizontal");
}

#[test]
fn the_docs_list_every_ruler_setting() {
    let docs = include_str!("../../../../docs/commands.md");
    let mut s = Session::new().unwrap();
    for field in ruler(&mut s).as_object().unwrap().keys() {
        assert!(
            docs.contains(&format!("| `ruler.{field}` |")),
            "docs/commands.md has no row for `ruler.{field}`"
        );
    }
}

#[test]
fn window_commands_are_unsupported_headless_and_change_nothing() {
    let disk = Disk::new();
    let mut s = disk.open();
    for (id, params) in [
        (
            "ruler.show",
            json!({"orientation": "vertical", "length": 300}),
        ),
        ("ruler.show", json!({})),
        ("ruler.hide", json!({})),
        ("ruler.keep_on_top", json!({})),
    ] {
        assert_eq!(fails(&mut s, id, params), ErrorCode::Unsupported, "{id}");
    }
    assert!(!disk.file().exists(), "nothing was saved");
    assert_eq!(s.pending_window_requests(), 0);
}

#[test]
fn window_commands_queue_one_request_each_with_a_window() {
    let disk = Disk::new();
    let mut s = disk.open();
    s.set_has_window(true);
    let v = run(
        &mut s,
        "ruler.show",
        json!({"orientation": "vertical", "length": 300}),
    );
    assert_eq!(v["ruler"]["orientation"], "vertical");
    assert_eq!(v["ruler"]["length"], 300);
    assert_eq!(
        v["previous"],
        json!({"orientation": "horizontal", "length": 600})
    );
    assert_eq!(ruler(&mut disk.open())["length"], 300);
    assert_eq!(
        s.take_window_requests(),
        [WindowRequest::OpenTool { tool: Tool::Ruler }]
    );
    let v = run(&mut s, "ruler.show", json!({}));
    assert_eq!(v["previous"], json!({}));
    assert_eq!(
        run(&mut s, "ruler.keep_on_top", json!({})),
        json!({"tool": "ruler"})
    );
    assert_eq!(
        run(&mut s, "ruler.hide", json!({})),
        json!({"tool": "ruler"})
    );
    assert_eq!(
        s.take_window_requests(),
        [
            WindowRequest::OpenTool { tool: Tool::Ruler },
            WindowRequest::ShowWindowMenu { tool: Tool::Ruler },
            WindowRequest::CloseTool { tool: Tool::Ruler },
        ]
    );
    // A bad length opens nothing.
    assert_eq!(
        fails(&mut s, "ruler.show", json!({"length": 1})),
        ErrorCode::BadParams
    );
    assert_eq!(s.pending_window_requests(), 0);
}

#[test]
fn a_command_with_nothing_to_change_works_on_a_read_only_config() {
    let disk = Disk::new();
    std::fs::create_dir_all(disk.file().parent().unwrap()).unwrap();
    // A newer Shade's file: readable, but this version will not overwrite it.
    std::fs::write(
        disk.file(),
        r#"{"version": 99, "settings": {"ruler": {"length": 800}}}"#,
    )
    .unwrap();
    let mut s = disk.open();
    s.set_has_window(true);
    let v = run(&mut s, "ruler.show", json!({}));
    assert_eq!(v["previous"], json!({}));
    assert_eq!(v["ruler"]["length"], 800);
    assert_eq!(
        s.take_window_requests(),
        [WindowRequest::OpenTool { tool: Tool::Ruler }]
    );
    let v = run(&mut s, "ruler.style.set", json!({}));
    assert_eq!(v["previous"], json!({}));
    assert_eq!(fails(&mut s, "ruler.rotate", json!({})), ErrorCode::Io);
}

#[test]
fn closing_the_ruler_ends_a_resize_drag() {
    let mut s = Session::new().unwrap();
    s.set_has_window(true);
    run(
        &mut s,
        "ruler.length.set",
        json!({"px": 610, "coalesce": "end"}),
    );
    run(&mut s, "ruler.hide", json!({}));
    let v = run(
        &mut s,
        "ruler.length.set",
        json!({"px": 620, "coalesce": "end"}),
    );
    assert_eq!(v["previous"], json!({"length": 610}));
}
