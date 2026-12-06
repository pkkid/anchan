//! The `palette.*` commands through `Session::execute`: every command, undo of every edit,
//! confirm for delete and overwriting exports, and import and export through every format.
#![cfg(test)]

use anchan_core::ErrorCode;
use anchan_engine::{Config, History, Session};
use anchan_fs::AppDirs;
use anchan_fs::testing::TempDir;
use serde_json::{Value, json};

use crate::support::{fails, run};

fn session() -> Session {
    Session::new().unwrap()
}

fn get(s: &mut Session, name: &str) -> Value {
    run(s, "palette.get", json!({ "name": name }))
}

/// `(name, hex)` of each color in a palette.
fn colors(s: &mut Session, name: &str) -> Vec<(String, String)> {
    get(s, name)["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_owned(),
                c["color"]["hex"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn names(s: &mut Session) -> Vec<String> {
    run(s, "palette.list", json!({}))["palettes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A session with "Brand" (red, blue named "Sky") and "Other" (green).
fn brand() -> Session {
    let mut s = session();
    run(
        &mut s,
        "palette.create",
        json!({ "name": "Brand", "colors": ["#ff0000", { "color": "#0000ff", "name": "Sky" }] }),
    );
    run(
        &mut s,
        "palette.create",
        json!({ "name": "Other", "colors": ["#00ff00"] }),
    );
    s.undo_mut().clear(History::Palette);
    s
}

/// The list plus every palette in full.
fn snapshot(s: &mut Session) -> Value {
    let list = run(s, "palette.list", json!({}));
    let full: Vec<Value> = names(s).iter().map(|n| get(s, n)).collect();
    json!({ "list": list, "full": full })
}

/// Runs an edit, then checks undo puts back exactly the state before and redo the state after.
fn check_undo(s: &mut Session, id: &str, params: Value) {
    let before = snapshot(s);
    run(s, id, params);
    let after = snapshot(s);
    assert_ne!(before, after, "{id} changed nothing");
    run(s, "palette.undo", json!({}));
    assert_eq!(snapshot(s), before, "undo of {id}");
    run(s, "palette.redo", json!({}));
    assert_eq!(snapshot(s), after, "redo of {id}");
}

#[test]
fn create_list_and_get() {
    let mut s = session();
    assert_eq!(
        run(&mut s, "palette.list", json!({})),
        json!({ "active": null, "palettes": [] })
    );
    let p = run(
        &mut s,
        "palette.create",
        json!({ "name": "  Brand ", "colors": ["#ff0000", { "color": "rgb(0, 0, 255)", "name": "Sky" }] }),
    );
    assert_eq!(p["id"], 1);
    assert_eq!(p["name"], "Brand");
    assert_eq!(p["active"], true, "the first palette becomes active");
    assert_eq!(p["auto"], Value::Null);
    assert_eq!(p["colors"][0]["index"], 0);
    assert_eq!(
        p["colors"][0]["name"], "Red",
        "a new color gets its nearest name"
    );
    assert_eq!(p["colors"][1]["name"], "Sky");
    assert_eq!(p["colors"][1]["color"]["hex"], "#0000FF");
    let q = run(&mut s, "palette.create", json!({ "name": "Empty" }));
    assert_eq!(
        (q["id"].clone(), q["active"].clone()),
        (json!(2), json!(false))
    );
    assert_eq!(get(&mut s, "brand"), p, "names match ignoring case");

    let list = run(&mut s, "palette.list", json!({}));
    assert_eq!(list["active"], 1);
    assert_eq!(
        list["palettes"][0],
        json!({ "id": 1, "name": "Brand", "active": true, "auto": null, "count": 2, "colors": ["#FF0000", "#0000FF"] })
    );
    let found = |s: &mut Session, q: &str| -> Vec<Value> {
        run(s, "palette.list", json!({ "query": q }))["palettes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].clone())
            .collect()
    };
    assert_eq!(found(&mut s, "EMP"), [json!("Empty")]);
    assert_eq!(found(&mut s, "sky"), [json!("Brand")], "color names match");
    assert_eq!(found(&mut s, "#0000ff"), [json!("Brand")], "hex matches");
    assert_eq!(found(&mut s, " "), [json!("Brand"), json!("Empty")]);
    assert!(found(&mut s, "zzz").is_empty());
}

#[test]
fn create_and_rename_check_names() {
    let mut s = brand();
    for name in ["brand", "", "  ", "Recent Colors", "a\tb", &"x".repeat(257)] {
        assert_eq!(
            fails(&mut s, "palette.create", json!({ "name": name })),
            ErrorCode::BadParams,
            "{name:?}"
        );
    }
    assert_eq!(
        fails(
            &mut s,
            "palette.create",
            json!({ "name": "X", "colors": ["nope"] })
        ),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.rename",
            json!({ "name": "Brand", "to": "other" })
        ),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.rename",
            json!({ "name": "Nope", "to": "X" })
        ),
        ErrorCode::NotFound
    );
    assert_eq!(names(&mut s), ["Brand", "Other"], "failures change nothing");
    // A rename to the same name records nothing; a case change is a rename.
    run(
        &mut s,
        "palette.rename",
        json!({ "name": "Brand", "to": "Brand" }),
    );
    assert!(!s.undo().can_undo(History::Palette));
    run(
        &mut s,
        "palette.rename",
        json!({ "name": "Brand", "to": "BRAND" }),
    );
    assert_eq!(names(&mut s), ["BRAND", "Other"]);
}

#[test]
fn every_edit_undoes_and_redoes() {
    let mut s = brand();
    check_undo(
        &mut s,
        "palette.create",
        json!({ "name": "New", "colors": ["#123456"] }),
    );
    check_undo(
        &mut s,
        "palette.rename",
        json!({ "name": "New", "to": "Newer" }),
    );
    check_undo(&mut s, "palette.activate", json!({ "name": "Other" }));
    check_undo(
        &mut s,
        "palette.color.add",
        json!({ "palette": "Other", "color": "#ffffff" }),
    );
    check_undo(
        &mut s,
        "palette.color.rename",
        json!({ "palette": "Brand", "index": 1, "name": "Deep" }),
    );
    check_undo(
        &mut s,
        "palette.color.set",
        json!({ "palette": "Brand", "index": 0, "color": "#00ffff" }),
    );
    check_undo(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 0, "to_index": 1 }),
    );
    check_undo(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 0, "to_palette": "Other", "to_index": 0 }),
    );
    check_undo(
        &mut s,
        "palette.color.remove",
        json!({ "palette": "Brand", "index": 0 }),
    );
    check_undo(
        &mut s,
        "palette.delete",
        json!({ "name": "Brand", "confirm": true }),
    );
    check_undo(
        &mut s,
        "palette.delete",
        json!({ "name": "Other", "confirm": true }),
    );
    let dir = TempDir::new("m1.10-palette-undo").unwrap();
    let path = dir.path().join("in.gpl");
    std::fs::write(&path, "GIMP Palette\nName: Imported\n#\n  1   2   3\tOne\n").unwrap();
    check_undo(
        &mut s,
        "palette.import",
        json!({ "path": path.to_str().unwrap() }),
    );
}

#[test]
fn delete_needs_confirm_and_moves_active_to_a_neighbour() {
    let mut s = brand();
    run(&mut s, "palette.create", json!({ "name": "Third" }));
    for params in [
        json!({ "name": "Brand" }),
        json!({ "name": "Brand", "confirm": false }),
    ] {
        assert_eq!(
            fails(&mut s, "palette.delete", params),
            ErrorCode::NeedsConfirm
        );
    }
    assert_eq!(
        names(&mut s),
        ["Brand", "Other", "Third"],
        "nothing deleted without confirm"
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.delete",
            json!({ "name": "Nope", "confirm": true })
        ),
        ErrorCode::NotFound
    );
    let v = run(
        &mut s,
        "palette.delete",
        json!({ "name": "Brand", "confirm": true }),
    );
    assert_eq!(
        v,
        json!({ "deleted": { "id": 1, "name": "Brand" }, "active": 2 })
    );
    run(&mut s, "palette.activate", json!({ "name": "Third" }));
    let v = run(
        &mut s,
        "palette.delete",
        json!({ "name": "Third", "confirm": true }),
    );
    assert_eq!(v["active"], 2, "the one before when it was last");
    let v = run(
        &mut s,
        "palette.delete",
        json!({ "name": "Other", "confirm": true }),
    );
    assert_eq!(v["active"], Value::Null);
    // Ids are never reused, even after undoing a create.
    run(&mut s, "palette.undo", json!({}));
    let p = run(&mut s, "palette.create", json!({ "name": "Fresh" }));
    assert_eq!(p["id"], 4);
}

#[test]
fn activate_and_the_active_default() {
    let mut s = session();
    assert_eq!(
        fails(&mut s, "palette.color.add", json!({ "color": "#fff" })),
        ErrorCode::NotFound,
        "no active palette"
    );
    run(&mut s, "palette.create", json!({ "name": "A" }));
    run(&mut s, "palette.create", json!({ "name": "B" }));
    let v = run(&mut s, "palette.activate", json!({ "name": "b" }));
    assert_eq!(
        (v["name"].clone(), v["active"].clone()),
        (json!("B"), json!(true))
    );
    let steps = s.undo().undo_len(History::Palette);
    run(&mut s, "palette.activate", json!({ "name": "B" }));
    assert_eq!(
        s.undo().undo_len(History::Palette),
        steps,
        "no-op records nothing"
    );
    run(&mut s, "palette.color.add", json!({ "color": "#fff" }));
    assert_eq!(
        colors(&mut s, "B").len(),
        1,
        "palette? defaults to the active one"
    );
    assert_eq!(colors(&mut s, "A").len(), 0);
}

#[test]
fn color_edits() {
    let mut s = brand();
    let v = run(
        &mut s,
        "palette.color.add",
        json!({ "palette": "Brand", "color": "#ffff00", "name": " Sun " }),
    );
    assert_eq!(v["index"], 2);
    assert_eq!(v["palette"]["colors"][2]["name"], "Sun");
    for params in [
        json!({ "palette": "Brand", "color": "nope" }),
        json!({ "palette": "Brand", "color": "#fff", "name": "" }),
    ] {
        assert_eq!(
            fails(&mut s, "palette.color.add", params),
            ErrorCode::BadParams
        );
    }
    assert_eq!(
        fails(
            &mut s,
            "palette.color.add",
            json!({ "palette": "Nope", "color": "#fff" })
        ),
        ErrorCode::NotFound
    );
    for id in [
        "palette.color.remove",
        "palette.color.rename",
        "palette.color.set",
        "palette.color.move",
    ] {
        let mut params = json!({ "palette": "Brand", "index": 3, "name": "x", "color": "#000" });
        let map = params.as_object_mut().unwrap();
        if id != "palette.color.rename" {
            map.remove("name");
        }
        if !id.ends_with(".set") {
            map.remove("color");
        }
        assert_eq!(fails(&mut s, id, params), ErrorCode::BadParams, "{id}");
    }

    run(
        &mut s,
        "palette.color.rename",
        json!({ "palette": "Brand", "index": 0, "name": "Fire" }),
    );
    // A color keeping its default name follows the new color; a chosen name stays.
    run(
        &mut s,
        "palette.color.set",
        json!({ "palette": "Brand", "index": 0, "color": "#00ff00" }),
    );
    run(
        &mut s,
        "palette.color.set",
        json!({ "palette": "Brand", "index": 2, "color": "#ffffff" }),
    );
    assert_eq!(
        colors(&mut s, "Brand"),
        [
            ("Fire".to_owned(), "#00FF00".to_owned()),
            ("Sky".to_owned(), "#0000FF".to_owned()),
            ("Sun".to_owned(), "#FFFFFF".to_owned()),
        ]
    );
    run(
        &mut s,
        "palette.color.add",
        json!({ "palette": "Brand", "color": "#ff0000" }),
    );
    run(
        &mut s,
        "palette.color.set",
        json!({ "palette": "Brand", "index": 3, "color": "#000000" }),
    );
    assert_eq!(colors(&mut s, "Brand")[3].0, "Black");

    run(
        &mut s,
        "palette.color.remove",
        json!({ "palette": "Brand", "index": 3 }),
    );
    assert_eq!(colors(&mut s, "Brand").len(), 3);
}

#[test]
fn color_set_coalesces_a_drag_into_one_step() {
    let mut s = brand();
    for v in ["#100000", "#200000", "#300000"] {
        run(
            &mut s,
            "palette.color.set",
            json!({ "palette": "Brand", "index": 0, "color": v, "coalesce": "drag" }),
        );
    }
    assert_eq!(s.undo().undo_len(History::Palette), 1);
    run(&mut s, "palette.undo", json!({}));
    assert_eq!(
        colors(&mut s, "Brand")[0],
        ("Red".to_owned(), "#FF0000".to_owned())
    );
    run(&mut s, "palette.redo", json!({}));
    assert_eq!(colors(&mut s, "Brand")[0].1, "#300000");
}

#[test]
fn color_move_within_and_between_palettes() {
    let mut s = brand();
    run(
        &mut s,
        "palette.color.add",
        json!({ "palette": "Brand", "color": "#ffff00", "name": "Sun" }),
    );
    let v = run(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 0 }),
    );
    assert_eq!(v["index"], 2, "to the end by default");
    let order: Vec<String> = colors(&mut s, "Brand").into_iter().map(|c| c.0).collect();
    assert_eq!(order, ["Sky", "Sun", "Red"]);
    run(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 2, "to_index": 0 }),
    );
    let order: Vec<String> = colors(&mut s, "Brand").into_iter().map(|c| c.0).collect();
    assert_eq!(order, ["Red", "Sky", "Sun"]);
    let steps = s.undo().undo_len(History::Palette);
    run(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 1, "to_index": 1 }),
    );
    assert_eq!(
        s.undo().undo_len(History::Palette),
        steps,
        "a move in place records nothing"
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.color.move",
            json!({ "palette": "Brand", "index": 0, "to_index": 3 })
        ),
        ErrorCode::BadParams
    );

    let v = run(
        &mut s,
        "palette.color.move",
        json!({ "palette": "Brand", "index": 1, "to_palette": "other", "to_index": 0 }),
    );
    assert_eq!(v["palette"]["name"], "Other");
    assert_eq!(v["from"]["name"], "Brand");
    assert_eq!(v["index"], 0);
    assert_eq!(colors(&mut s, "Other")[0].0, "Sky");
    assert_eq!(colors(&mut s, "Brand").len(), 2);
    assert_eq!(
        s.undo().undo_len(History::Palette),
        steps + 1,
        "a move is one step"
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.color.move",
            json!({ "palette": "Brand", "index": 0, "to_palette": "Nope" })
        ),
        ErrorCode::NotFound
    );
}

/// Each format's file, and what Anchan reads back from it.
const READABLE: [(&str, &str); 4] = [
    ("gpl", "gpl"),
    ("ase", "ase"),
    ("json", "json"),
    ("txt", "hex"),
];

#[test]
fn export_and_import_round_trip_through_every_format() {
    let dir = TempDir::new("m1.10-palette-formats").unwrap();
    let mut s = brand();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    for (ext, format) in READABLE {
        let file = path(&format!("brand.{ext}"));
        let v = run(
            &mut s,
            "palette.export",
            json!({ "name": "Brand", "path": file }),
        );
        assert_eq!(v["format"], format, "from the extension");
        assert_eq!(v["colors"], 2);
        assert_eq!(
            v["bytes"].as_u64().unwrap(),
            std::fs::metadata(&file).unwrap().len()
        );

        // Into its own palette name, then compare the colors.
        let back = run(
            &mut s,
            "palette.import",
            json!({ "path": file, "name": format!("from {format}") }),
        );
        assert_eq!(back["format"], format);
        let want: Vec<String> = colors(&mut s, "Brand").into_iter().map(|c| c.1).collect();
        let got: Vec<(String, String)> = colors(&mut s, &format!("from {format}"));
        assert_eq!(
            got.iter().map(|c| c.1.clone()).collect::<Vec<_>>(),
            want,
            "{format}"
        );
        if format == "hex" {
            // Hex lists carry no names: imported colors get their nearest name.
            assert_eq!(got[1].0, "Blue");
        } else {
            assert_eq!(got[1].0, "Sky", "{format} keeps names");
        }
    }
    for format in ["css", "scss"] {
        let file = path(&format!("brand.{format}"));
        run(
            &mut s,
            "palette.export",
            json!({ "name": "Brand", "path": file }),
        );
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("#0000FF") || text.contains("#0000ff"),
            "{format}: {text}"
        );
        assert_eq!(
            fails(
                &mut s,
                "palette.import",
                json!({ "path": file, "format": format })
            ),
            ErrorCode::BadParams,
            "{format} is export only"
        );
    }
}

#[test]
fn export_is_deterministic_and_matches_the_writer() {
    let dir = TempDir::new("m1.10-palette-golden").unwrap();
    let mut s = brand();
    let a = dir.path().join("a.gpl");
    let b = dir.path().join("b.gpl");
    run(
        &mut s,
        "palette.export",
        json!({ "name": "Brand", "path": a.to_str().unwrap() }),
    );
    run(
        &mut s,
        "palette.export",
        json!({ "name": "brand", "path": b.to_str().unwrap(), "format": "gpl" }),
    );
    let bytes = std::fs::read(&a).unwrap();
    assert_eq!(bytes, std::fs::read(&b).unwrap());
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "GIMP Palette\nName: Brand\nColumns: 0\n#\n255   0   0\tRed\n  0   0 255\tSky\n"
    );
}

#[test]
fn export_needs_confirm_to_replace_a_file_and_a_known_format() {
    let dir = TempDir::new("m1.10-palette-overwrite").unwrap();
    let mut s = brand();
    let file = dir.path().join("out.gpl");
    std::fs::write(&file, "keep me").unwrap();
    let p = file.to_str().unwrap();
    for params in [
        json!({ "name": "Brand", "path": p }),
        json!({ "name": "Brand", "path": p, "confirm": false }),
    ] {
        assert_eq!(
            fails(&mut s, "palette.export", params),
            ErrorCode::NeedsConfirm
        );
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep me");
    run(
        &mut s,
        "palette.export",
        json!({ "name": "Brand", "path": p, "confirm": true }),
    );
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("GIMP Palette")
    );
    assert!(
        !s.undo().can_undo(History::Palette),
        "an export is not a palette edit"
    );

    let odd = dir.path().join("out.palette");
    assert_eq!(
        fails(
            &mut s,
            "palette.export",
            json!({ "name": "Brand", "path": odd.to_str().unwrap() })
        ),
        ErrorCode::BadParams
    );
    run(
        &mut s,
        "palette.export",
        json!({ "name": "Brand", "path": odd.to_str().unwrap(), "format": "json" }),
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.export",
            json!({ "name": "Nope", "path": dir.path().join("n.gpl").to_str().unwrap() })
        ),
        ErrorCode::NotFound
    );
    let missing_dir = dir.path().join("no").join("such.gpl");
    assert_ne!(
        s.execute(
            "palette.export",
            json!({ "name": "Brand", "path": missing_dir.to_str().unwrap() })
        )
        .map(|_| ()),
        Ok(())
    );
}

#[test]
fn import_picks_the_format_and_the_name() {
    let dir = TempDir::new("m1.10-palette-import").unwrap();
    let mut s = session();
    let write = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_str().unwrap().to_owned()
    };
    // No extension: sniffed. No palette name in the file: the file name.
    let hex = write("swatches", b"#ff0000\n#00ff00 Leaf\n");
    let v = run(&mut s, "palette.import", json!({ "path": hex }));
    assert_eq!(
        (v["format"].clone(), v["name"].clone()),
        (json!("hex"), json!("swatches"))
    );
    assert_eq!(v["active"], true, "the first palette becomes active");
    assert_eq!(colors(&mut s, "swatches")[0].0, "Red");
    let gpl = write("noext", b"GIMP Palette\nName: Sniffed\n#\n0 0 0\tInk\n");
    assert_eq!(
        run(&mut s, "palette.import", json!({ "path": gpl }))["format"],
        "gpl"
    );
    // A taken name gets a number.
    let again = run(&mut s, "palette.import", json!({ "path": gpl }));
    assert_eq!(again["name"], "Sniffed 2");
    // An explicit format wins over the extension.
    let json_as_txt = write("data.txt", br#"{"version": 1, "name": "J", "colors": []}"#);
    assert_eq!(
        run(
            &mut s,
            "palette.import",
            json!({ "path": json_as_txt, "format": "json" })
        )["name"],
        "J"
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.import",
            json!({ "path": gpl, "name": "J" })
        ),
        ErrorCode::BadParams,
        "an explicit name must be free"
    );
    let bad = write("bad.gpl", b"not a palette");
    assert_eq!(
        fails(&mut s, "palette.import", json!({ "path": bad })),
        ErrorCode::BadParams
    );
    let missing = dir.path().join("missing.gpl");
    assert_eq!(
        fails(
            &mut s,
            "palette.import",
            json!({ "path": missing.to_str().unwrap() })
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        fails(
            &mut s,
            "palette.import",
            json!({ "path": hex, "format": "png" })
        ),
        ErrorCode::BadParams
    );
}

fn open(dirs: &AppDirs) -> Session {
    session().with_config(Config::open_in(dirs).unwrap())
}

#[test]
fn palettes_persist_in_the_config_file_with_unknown_fields() {
    let dir = TempDir::new("m1.10-palette-config").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let file = dirs.config_file();
    {
        let mut s = open(&dirs);
        run(
            &mut s,
            "settings.set",
            json!({ "key": "general.style", "value": "dark" }),
        );
        run(
            &mut s,
            "palette.create",
            json!({ "name": "Brand", "colors": ["#ff0000"] }),
        );
    }
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(on_disk["settings"]["general"]["style"], "dark");
    assert_eq!(on_disk["palettes"]["active"], 1);
    assert_eq!(on_disk["palettes"]["next_id"], 2);
    assert_eq!(on_disk["palettes"]["items"][0]["name"], "Brand");
    assert_eq!(on_disk["palettes"]["items"][0]["colors"][0]["name"], "Red");

    // Hand edits Anchan does not know survive the next change.
    let mut edited = on_disk.clone();
    edited["palettes"]["note"] = json!("mine");
    edited["palettes"]["items"][0]["tags"] = json!(["work"]);
    edited["palettes"]["items"][0]["colors"][0]["pinned"] = json!(true);
    std::fs::write(&file, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
    let mut s = open(&dirs);
    assert_eq!(colors(&mut s, "Brand").len(), 1);
    run(&mut s, "palette.color.add", json!({ "color": "#00f" }));
    run(&mut s, "palette.undo", json!({}));
    run(&mut s, "palette.redo", json!({}));
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(back["palettes"]["note"], "mine");
    assert_eq!(back["palettes"]["items"][0]["tags"], json!(["work"]));
    assert_eq!(back["palettes"]["items"][0]["colors"][0]["pinned"], true);
    assert_eq!(
        back["palettes"]["items"][0]["colors"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(back["settings"], on_disk["settings"]);
}

#[test]
fn a_palette_anchan_cannot_read_is_reported_and_never_overwritten() {
    let dir = TempDir::new("m1.10-palette-bad").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let file = dirs.config_file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let text =
        r#"{"version": 1, "palettes": {"items": [{"id": 1, "name": "Good"}, {"name": "no id"}]}}"#;
    std::fs::write(&file, text).unwrap();
    let mut s = open(&dirs);
    let list = run(&mut s, "palette.list", json!({}));
    assert_eq!(list["palettes"].as_array().unwrap().len(), 1);
    assert!(
        list["problem"].as_str().unwrap().contains("palette 1"),
        "{list}"
    );
    assert_eq!(get(&mut s, "Good")["id"], 1);
    assert_eq!(
        fails(&mut s, "palette.create", json!({ "name": "New" })),
        ErrorCode::Io
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    // Settings, in their own section, still save.
    run(
        &mut s,
        "settings.set",
        json!({ "key": "general.style", "value": "dark" }),
    );
}

#[test]
fn palettes_reorder_and_undo() {
    let mut s = Session::new().unwrap();
    for name in ["A", "B", "C"] {
        run(&mut s, "palette.create", json!({ "name": name }));
    }
    let order = |s: &mut Session| -> Vec<String> {
        run(s, "palette.list", json!({}))["palettes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let moved = run(
        &mut s,
        "palette.move",
        json!({ "name": "c", "to_index": 0 }),
    );
    assert_eq!(moved["index"], 0);
    assert_eq!(order(&mut s), ["C", "A", "B"]);
    run(
        &mut s,
        "palette.move",
        json!({ "name": "A", "to_index": 2 }),
    );
    assert_eq!(order(&mut s), ["C", "B", "A"]);
    assert_eq!(
        fails(
            &mut s,
            "palette.move",
            json!({ "name": "A", "to_index": 3 })
        ),
        ErrorCode::BadParams
    );
    run(&mut s, "palette.undo", json!({}));
    assert_eq!(order(&mut s), ["C", "A", "B"]);
}

#[test]
fn a_color_can_be_added_at_a_place() {
    let mut s = Session::new().unwrap();
    run(
        &mut s,
        "palette.create",
        json!({ "name": "A", "colors": ["#000000", "#ffffff"] }),
    );
    let v = run(
        &mut s,
        "palette.color.add",
        json!({ "palette": "A", "color": "#ff0000", "index": 1 }),
    );
    assert_eq!(v["index"], 1);
    let hexes: Vec<String> = v["palette"]["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(hexes, ["#000000", "#FF0000", "#FFFFFF"]);
    assert_eq!(
        fails(
            &mut s,
            "palette.color.add",
            json!({ "palette": "A", "color": "#ff0000", "index": 9 })
        ),
        ErrorCode::BadParams
    );
}
