//! The eyedropper over the Fixture: `pick.loupe.*` and `pick.sample` (docs/commands.md, pick).
#![cfg(test)]

use anchan_core::{Color, Error, ErrorCode};
use anchan_engine::{Config, History, Session, Tool, WindowRequest};
use anchan_fs::AppDirs;
use anchan_fs::testing::TempDir;
use anchan_platform::{
    ClipboardData, ColorSampler, Fixture, Platform, RgbaImage, Service, Services,
};
use serde_json::{Value, json};

use crate::support::{fails, hex, run};

/// A 3x1 screen: red, green, blue.
fn screen() -> RgbaImage {
    RgbaImage::new(3, 1, vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]).unwrap()
}

fn session(fx: &Fixture) -> Session {
    Session::new().unwrap().with_platform(Platform::fixture(fx))
}

fn clip(fx: &Fixture) -> Option<String> {
    match fx.clipboard() {
        Some(ClipboardData::Text(t)) => Some(t),
        _ => None,
    }
}

/// The hex values of "Recent colors", from `palette.get`.
fn recent(s: &mut Session) -> Vec<String> {
    match s.execute("palette.get", json!({ "name": "Recent colors" })) {
        Ok(v) => v["colors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
            .collect(),
        Err(e) if e.code == ErrorCode::NotFound => Vec::new(),
        Err(e) => panic!("palette.get: {e}"),
    }
}

fn palette_hexes(s: &mut Session, name: &str) -> Vec<String> {
    run(s, "palette.get", json!({ "name": name }))["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn open_then_commit_sets_copies_and_records_in_the_config_file() {
    let dir = TempDir::new("m2.10-loupe-commit").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx).with_config(Config::open_in(&dirs).unwrap());
    s.set_has_window(true);

    let v = run(&mut s, "pick.loupe.open", json!({}));
    assert_eq!(v["width"], 3);
    assert_eq!(v["height"], 1);
    assert_eq!(v["scale"], 1.0);
    assert_eq!(
        s.loupe().unwrap().image(),
        &screen(),
        "the UI reads the frozen screen"
    );

    let v = run(&mut s, "pick.loupe.commit", json!({ "x": 1, "y": 0 }));
    assert_eq!(v["open"], false);
    assert_eq!(v["color"]["hex"], "#00FF00");
    assert_eq!(v["copied"], json!({ "format": "hex", "text": "#00FF00" }));
    assert_eq!(hex(&s), "#00FF00");
    assert!(s.loupe().is_none(), "a plain commit closes the loupe");
    assert_eq!(clip(&fx).as_deref(), Some("#00FF00"));
    assert_eq!(recent(&mut s), ["#00FF00"]);
    assert_eq!(
        s.take_window_requests(),
        [WindowRequest::OpenTool { tool: Tool::Pick }],
        "copy-show shows Pick, in the size it was left in"
    );

    // It is in anchan.json on disk.
    let file: Value = serde_json::from_slice(&std::fs::read(dirs.config_file()).unwrap()).unwrap();
    let items = file["palettes"]["items"].as_array().unwrap();
    let today = items
        .iter()
        .find(|p| p["auto"] == "recent")
        .expect("Recent colors in anchan.json");
    assert_eq!(today["name"], "Recent colors");
    assert_eq!(today["colors"].as_array().unwrap().len(), 1);

    // One Pick undo step puts the color back; the pick stays in "Recent colors".
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");
    assert_eq!(recent(&mut s), ["#00FF00"]);
}

#[test]
fn after_pick_copy_uses_the_first_starred_format_and_show_only_does_not_copy() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pick.starred_formats", "value": ["rgb", "hex"] }),
    );
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pick.after_pick", "value": "copy" }),
    );
    run(&mut s, "pick.loupe.open", json!({}));
    let v = run(&mut s, "pick.loupe.commit", json!({ "x": 0, "y": 0 }));
    assert_eq!(v["copied"]["format"], "rgb");
    assert_eq!(clip(&fx).as_deref(), Some("rgb(255, 0, 0)"));

    run(
        &mut s,
        "settings.set",
        json!({ "key": "pick.after_pick", "value": "show" }),
    );
    fx.set_clipboard(None);
    run(&mut s, "pick.loupe.open", json!({}));
    let v = run(&mut s, "pick.loupe.commit", json!({ "x": 2, "y": 0 }));
    assert_eq!(v["copied"], Value::Null);
    assert_eq!(fx.clipboard(), None);
    assert_eq!(hex(&s), "#0000FF");
}

#[test]
fn multi_pick_adds_each_color_to_the_active_palette() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    run(&mut s, "palette.create", json!({ "name": "Brand" }));

    run(&mut s, "pick.loupe.open", json!({}));
    for x in [0, 2] {
        let v = run(
            &mut s,
            "pick.loupe.commit",
            json!({ "x": x, "y": 0, "add": true }),
        );
        assert_eq!(v["open"], true);
    }
    assert_eq!(s.loupe().unwrap().picks().len(), 2);
    assert_eq!(
        hex(&s),
        "#3584E4",
        "nothing changes until the multi-pick finishes"
    );
    assert!(palette_hexes(&mut s, "Brand").is_empty());

    let v = run(&mut s, "pick.loupe.finish", json!({}));
    assert_eq!(v["open"], false);
    assert_eq!(v["picks"].as_array().unwrap().len(), 2);
    assert_eq!(palette_hexes(&mut s, "Brand"), ["#FF0000", "#0000FF"]);
    assert_eq!(recent(&mut s), ["#0000FF", "#FF0000"], "newest first");
    assert_eq!(hex(&s), "#0000FF");
    assert_eq!(clip(&fx).as_deref(), Some("#0000FF"));
    assert!(s.loupe().is_none());

    // The whole multi-pick is one Pick step: undo takes the colors out of the palette too.
    assert_eq!(s.undo().undo_len(History::Pick), 1);
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");
    assert!(palette_hexes(&mut s, "Brand").is_empty());

    // A plain commit during a multi-pick saves the collection plus its own color.
    run(&mut s, "pick.loupe.open", json!({}));
    run(
        &mut s,
        "pick.loupe.commit",
        json!({ "x": 0, "y": 0, "add": true }),
    );
    run(&mut s, "pick.loupe.commit", json!({ "x": 1, "y": 0 }));
    assert_eq!(palette_hexes(&mut s, "Brand"), ["#FF0000", "#00FF00"]);
}

#[test]
fn multi_pick_needs_an_active_palette() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    run(&mut s, "pick.loupe.open", json!({}));
    assert_eq!(
        fails(
            &mut s,
            "pick.loupe.commit",
            json!({ "x": 0, "y": 0, "add": true })
        ),
        ErrorCode::NotFound
    );
    assert!(s.loupe().unwrap().picks().is_empty());
}

#[test]
fn cancel_restores_the_previous_color_and_records_nothing() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    run(&mut s, "palette.create", json!({ "name": "Brand" }));
    let undo_before = s.undo().undo_len(History::Palette);

    run(&mut s, "pick.loupe.open", json!({}));
    run(
        &mut s,
        "pick.loupe.commit",
        json!({ "x": 0, "y": 0, "add": true }),
    );
    let v = run(&mut s, "pick.loupe.cancel", json!({}));
    assert_eq!(v, json!({ "open": false, "dropped": 1 }));
    assert!(s.loupe().is_none());
    assert_eq!(hex(&s), "#3584E4");
    assert_eq!(fx.clipboard(), None);
    assert!(recent(&mut s).is_empty());
    assert!(palette_hexes(&mut s, "Brand").is_empty());
    assert!(!s.undo().can_undo(History::Pick));
    assert_eq!(s.undo().undo_len(History::Palette), undo_before);
}

#[test]
fn closed_loupe_commands_are_disabled_and_bad_pixels_are_bad_params() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    for id in [
        "pick.loupe.commit",
        "pick.loupe.finish",
        "pick.loupe.cancel",
    ] {
        let params = if id == "pick.loupe.commit" {
            json!({ "x": 0, "y": 0 })
        } else {
            json!({})
        };
        assert_eq!(fails(&mut s, id, params), ErrorCode::Disabled, "{id}");
    }
    run(&mut s, "pick.loupe.open", json!({}));
    assert_eq!(
        fails(&mut s, "pick.loupe.commit", json!({ "x": 3, "y": 0 })),
        ErrorCode::BadParams
    );
    assert!(s.loupe().is_some(), "a bad pixel keeps the loupe open");
    assert_eq!(hex(&s), "#3584E4");
}

#[test]
fn scripted_cancel_and_denial_surface_as_their_codes_and_change_nothing() {
    for code in [ErrorCode::Cancelled, ErrorCode::PermissionDenied] {
        let fx = Fixture::with_screen(screen());
        let mut s = session(&fx);

        fx.fail_next(Service::Screen, code);
        assert_eq!(fails(&mut s, "pick.loupe.open", json!({})), code);
        assert!(s.loupe().is_none());

        fx.fail_next(Service::Sampler, code);
        assert_eq!(fails(&mut s, "pick.sample", json!({})), code);

        // A failed copy after a commit leaves the loupe open and changes nothing.
        run(&mut s, "pick.loupe.open", json!({}));
        fx.fail_next(Service::Clipboard, code);
        assert_eq!(
            fails(&mut s, "pick.loupe.commit", json!({ "x": 0, "y": 0 })),
            code
        );
        assert!(s.loupe().is_some());

        assert_eq!(hex(&s), "#3584E4", "{code}");
        assert_eq!(fx.clipboard(), None);
        assert!(recent(&mut s).is_empty());
        assert!(!s.undo().can_undo(History::Pick));
    }
}

#[test]
fn without_a_screen_the_eyedropper_is_unsupported() {
    let mut s = Session::new().unwrap();
    assert_eq!(
        fails(&mut s, "pick.loupe.open", json!({})),
        ErrorCode::Unsupported
    );
    assert_eq!(
        fails(&mut s, "pick.sample", json!({})),
        ErrorCode::Unsupported
    );
}

#[test]
fn sample_picks_under_the_pointer_like_a_commit() {
    let fx = Fixture::with_screen(screen());
    fx.set_pointer(2, 0);
    let mut s = session(&fx);
    let v = run(&mut s, "pick.sample", json!({}));
    assert_eq!(v["color"]["hex"], "#0000FF");
    assert_eq!(v["picks"].as_array().unwrap().len(), 1);
    assert_eq!(clip(&fx).as_deref(), Some("#0000FF"));
    assert_eq!(recent(&mut s), ["#0000FF"]);
}

/// An eyedropper that returns colors in order, then `cancelled`.
struct Script(Vec<Color>);

impl ColorSampler for Script {
    fn pick(&mut self) -> Result<Color, Error> {
        if self.0.is_empty() {
            Err(Error::new(ErrorCode::Cancelled, "done"))
        } else {
            Ok(self.0.remove(0))
        }
    }
}

fn scripted(fx: &Fixture, colors: Vec<Color>) -> Session {
    let platform = Platform::new(
        "scripted",
        Services {
            screen: Box::new(fx.clone()),
            sampler: Box::new(Script(colors)),
            clipboard: Box::new(fx.clone()),
            shortcuts: Box::new(fx.clone()),
            tray: Box::new(fx.clone()),
            notifier: Box::new(fx.clone()),
            appearance: Box::new(fx.clone()),
            files: Box::new(fx.clone()),
            instance: Box::new(fx.clone()),
        },
    );
    Session::new().unwrap().with_platform(platform)
}

#[test]
fn sample_multi_picks_until_cancelled_into_the_active_palette() {
    let fx = Fixture::new();
    let red = Color::from_rgba8(255, 0, 0, 255);
    let green = Color::from_rgba8(0, 255, 0, 255);
    let mut s = scripted(&fx, vec![red, green]);
    assert_eq!(
        fails(&mut s, "pick.sample", json!({ "multi": true })),
        ErrorCode::NotFound,
        "multi needs an active palette"
    );
    run(&mut s, "palette.create", json!({ "name": "Brand" }));
    let v = run(&mut s, "pick.sample", json!({ "multi": true }));
    assert_eq!(v["picks"].as_array().unwrap().len(), 2);
    assert_eq!(palette_hexes(&mut s, "Brand"), ["#FF0000", "#00FF00"]);
    assert_eq!(recent(&mut s), ["#00FF00", "#FF0000"], "newest first");
    assert_eq!(hex(&s), "#00FF00");
    // Nothing left to pick: cancelled before the first pick changes nothing.
    assert_eq!(
        fails(&mut s, "pick.sample", json!({ "multi": true })),
        ErrorCode::Cancelled
    );
    assert_eq!(palette_hexes(&mut s, "Brand").len(), 2);
}

#[test]
fn pick_undo_survives_palette_edits_to_multi_picked_colors() {
    let fx = Fixture::with_screen(screen());
    let mut s = session(&fx);
    run(&mut s, "palette.create", json!({ "name": "Brand" }));
    run(&mut s, "pick.loupe.open", json!({}));
    for x in [0, 1, 2] {
        run(
            &mut s,
            "pick.loupe.commit",
            json!({ "x": x, "y": 0, "add": true }),
        );
    }
    run(&mut s, "pick.loupe.finish", json!({}));
    // The palette library removes the green one on its own stack.
    run(
        &mut s,
        "palette.color.remove",
        json!({ "palette": "Brand", "index": 1 }),
    );
    assert_eq!(palette_hexes(&mut s, "Brand"), ["#FF0000", "#0000FF"]);

    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");
    assert!(palette_hexes(&mut s, "Brand").is_empty());
    run(&mut s, "pick.redo", json!({}));
    assert_eq!(
        palette_hexes(&mut s, "Brand"),
        ["#FF0000", "#0000FF"],
        "redo puts back only what undo took out"
    );
}

#[test]
fn the_eyedropper_follows_the_magnifier_setting() {
    // On (the default): the loupe over a frozen screenshot, and nothing picked yet.
    let fx = Fixture::with_screen(screen());
    fx.set_pointer(1, 0);
    let mut s = session(&fx);
    let v = run(&mut s, "pick.eyedropper", json!({}));
    assert_eq!(v["magnifier"], json!(true));
    assert_eq!(v["width"], json!(3));
    assert!(s.loupe().is_some());
    assert_eq!(recent(&mut s), Vec::<String>::new());

    // Off: one pick through the desktop's picker, with no screenshot and no loupe.
    let fx = Fixture::with_screen(screen());
    fx.set_pointer(2, 0);
    let mut s = session(&fx);
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pick.magnifier", "value": false }),
    );
    let v = run(&mut s, "pick.eyedropper", json!({}));
    assert_eq!(v["magnifier"], json!(false));
    assert_eq!(v["color"]["hex"], json!("#0000FF"));
    assert!(s.loupe().is_none());
    assert_eq!(hex(&s), "#0000FF");
    assert_eq!(recent(&mut s), vec!["#0000FF".to_string()]);
}
