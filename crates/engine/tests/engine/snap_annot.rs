//! Annotation and tool commands through `Session::execute`: add, update, move, delete,
//! reorder, select, clear, the active tool and the remembered tool styles.
#![cfg(test)]

use std::path::PathBuf;

use serde_json::{Value, json};
use shade_core::{AnnotationId, ErrorCode};
use shade_engine::{Config, History, Session};
use shade_fs::AppDirs;
use shade_fs::testing::TempDir;
use shade_platform::{Fixture, Platform, RgbaImage};

fn screen() -> RgbaImage {
    RgbaImage::new(8, 6, vec![128; 8 * 6 * 4]).unwrap()
}

/// A session with an 8 x 6 capture open and nothing on its undo stack.
fn session() -> Session {
    let fixture = Fixture::with_screen(screen());
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture));
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    s.undo_mut().clear(History::Doc);
    s
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

fn steps(s: &Session) -> usize {
    s.undo().undo_len(History::Doc)
}

fn rect(s: &mut Session, x: f64, y: f64) -> u64 {
    let out = run(
        s,
        "snap.annot.add",
        json!({"kind": "rect", "geometry": {"rect": {"x": x, "y": y, "width": 4.0, "height": 2.0}}}),
    );
    out["id"].as_u64().unwrap()
}

fn number(s: &mut Session, x: f64) -> u64 {
    let out = run(
        s,
        "snap.annot.add",
        json!({"kind": "number", "geometry": {"center": {"x": x, "y": 1.0}}}),
    );
    out["id"].as_u64().unwrap()
}

fn order(s: &Session) -> Vec<u64> {
    let doc = s.snap().document().unwrap();
    doc.annotations().iter().map(|a| a.id.get()).collect()
}

fn id(n: u64) -> AnnotationId {
    AnnotationId::new(n).unwrap()
}

fn annotation(s: &Session, n: u64) -> Value {
    let out = s.snap().to_json();
    out["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == n)
        .cloned()
        .unwrap()
}

#[test]
fn add_uses_the_tool_style_and_is_one_step() {
    let mut s = session();
    let before = s.snap().clone();
    let out = run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "arrow", "geometry": {"start": {"x": 0, "y": 0}, "end": {"x": 5, "y": 5}},
               "style": {"color": "#00ff00", "heads": "both"}}),
    );
    assert_eq!(out["id"], 1);
    assert_eq!(out["dirty"], true);
    assert_eq!(steps(&s), 1);
    let a = annotation(&s, 1);
    assert_eq!(a["shape"]["style"]["heads"], "both");
    assert_eq!(a["shape"]["style"]["line"]["color"]["g"], 1.0);
    // The rest is the arrow tool's default style.
    assert_eq!(a["shape"]["style"]["line"]["width"], 4.0);
    assert_eq!(a["shape"]["control"], Value::Null);

    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before);

    let text = run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "text", "geometry": {"origin": {"x": 1, "y": 1}}, "text": "Hi\nthere"}),
    );
    let t = annotation(&s, text["id"].as_u64().unwrap());
    assert_eq!(t["shape"]["text"], "Hi\nthere");
}

#[test]
fn add_refuses_bad_shapes_and_changes_nothing() {
    let mut s = session();
    let cases = [
        json!({"kind": "rect", "geometry": {"center": {"x": 0, "y": 0}}}),
        json!({"kind": "rect", "geometry": {}}),
        json!({"kind": "rect", "geometry": {"rect": {"x": 0, "y": 0, "width": 1, "height": 1}}, "text": "no"}),
        json!({"kind": "rect", "geometry": {"rect": {"x": 0, "y": 0, "width": 1, "height": 1}}, "style": {"heads": "end"}}),
        json!({"kind": "pen", "geometry": {"points": []}}),
        json!({"kind": "pen", "geometry": {"points": [{"x": 0, "y": 0}]}, "style": {"width": 0.0}}),
        json!({"kind": "sparkle", "geometry": {}}),
        json!({"kind": "text", "geometry": {"origin": {"x": 0, "y": 0}}, "text": "bell\u{7}"}),
        json!({"kind": "number", "geometry": {"center": {"x": 0, "y": 0}, "kind": "rect"}}),
    ];
    for params in cases {
        assert_eq!(
            fails(&mut s, "snap.annot.add", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    assert_eq!(steps(&s), 0);
    assert!(order(&s).is_empty());

    run(&mut s, "snap.new", json!({}));
    let rect =
        json!({"kind": "rect", "geometry": {"rect": {"x": 0, "y": 0, "width": 1, "height": 1}}});
    assert_eq!(fails(&mut s, "snap.annot.add", rect), ErrorCode::Disabled);
}

#[test]
fn a_coalesced_drag_of_moves_is_one_undo_step() {
    let mut s = session();
    let a = rect(&mut s, 0.0, 0.0);
    let b = rect(&mut s, 2.0, 2.0);
    let before = s.snap().clone();
    let n = steps(&s);
    for _ in 0..100 {
        run(
            &mut s,
            "snap.annot.move",
            json!({"ids": [a, b], "dx": 0.5, "dy": -0.25, "coalesce": "drag-1"}),
        );
    }
    assert_eq!(steps(&s), n + 1, "a drag is one step");
    assert_eq!(annotation(&s, a)["shape"]["rect"]["x"], 50.0);
    assert_eq!(annotation(&s, b)["shape"]["rect"]["y"], -23.0);
    let after = s.snap().clone();

    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before, "one undo puts the whole drag back");
    run(&mut s, "snap.redo", json!({}));
    assert_eq!(s.snap(), &after);

    // A new key, or no key, is a new step.
    run(
        &mut s,
        "snap.annot.move",
        json!({"ids": [a], "dx": 1, "dy": 0, "coalesce": "drag-2"}),
    );
    run(
        &mut s,
        "snap.annot.move",
        json!({"ids": [a], "dx": 1, "dy": 0}),
    );
    assert_eq!(steps(&s), n + 3);

    // A zero move records nothing; bad ids fail.
    run(
        &mut s,
        "snap.annot.move",
        json!({"ids": [a], "dx": 0, "dy": 0}),
    );
    assert_eq!(steps(&s), n + 3);
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.move",
            json!({"ids": [99], "dx": 0, "dy": 0})
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.move",
            json!({"ids": [99], "dx": 1, "dy": 0})
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.move",
            json!({"ids": [a, a], "dx": 1, "dy": 0})
        ),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.move",
            json!({"ids": [], "dx": 1, "dy": 0})
        ),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.move",
            json!({"ids": [a], "dx": 1e300, "dy": 0})
        ),
        ErrorCode::BadParams
    );
    assert_eq!(steps(&s), n + 3);
}

#[test]
fn a_new_number_follows_the_highest_one_left_through_undo_and_redo() {
    let mut s = session();
    let num = |s: &Session, n: u64| s.snap().document().unwrap().number_of(id(n));
    let ones: Vec<u64> = (0..3).map(|i| number(&mut s, f64::from(i))).collect();
    assert_eq!(num(&s, ones[2]), Some(3));

    // Delete the top badge: the next one takes its number back.
    run(&mut s, "snap.annot.delete", json!({"ids": [ones[2]]}));
    let again = number(&mut s, 5.0);
    assert_eq!(num(&s, again), Some(3));
    // Undo the add and the delete, then redo both: the numbers follow the badges.
    let after = s.snap().clone();
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(order(&s), ones[..2]);
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(order(&s), ones);
    assert_eq!(num(&s, ones[2]), Some(3));
    run(&mut s, "snap.redo", json!({}));
    run(&mut s, "snap.redo", json!({}));
    assert_eq!(s.snap(), &after);
    assert_eq!(num(&s, again), Some(3));

    // A rectangle on top changes nothing; with every badge gone the next one is 1.
    rect(&mut s, 0.0, 0.0);
    let ids: Vec<u64> = vec![ones[0], ones[1], again];
    let four = number(&mut s, 6.0);
    assert_eq!(num(&s, four), Some(4));
    run(&mut s, "snap.annot.delete", json!({"ids": [four]}));
    run(&mut s, "snap.annot.delete", json!({"ids": ids}));
    let first = number(&mut s, 7.0);
    assert_eq!(num(&s, first), Some(1));
}

#[test]
fn deleting_a_number_renumbers_the_rest_and_undo_restores_it() {
    let mut s = session();
    let one = number(&mut s, 1.0);
    let r = rect(&mut s, 0.0, 0.0);
    let two = number(&mut s, 2.0);
    let three = number(&mut s, 3.0);
    let num = |s: &Session, n: u64| s.snap().document().unwrap().number_of(id(n));
    assert_eq!(
        (num(&s, one), num(&s, two), num(&s, three)),
        (Some(1), Some(2), Some(3))
    );
    assert_eq!(num(&s, r), None);

    let before = s.snap().clone();
    run(&mut s, "snap.annot.delete", json!({"ids": [one]}));
    assert_eq!((num(&s, two), num(&s, three)), (Some(1), Some(2)));
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before);
    assert_eq!(num(&s, one), Some(1));

    // Deleting several at once is one step and keeps the rest in order.
    let n = steps(&s);
    run(&mut s, "snap.annot.delete", json!({"ids": [two, one]}));
    assert_eq!(steps(&s), n + 1);
    assert_eq!(order(&s), [r, three]);
    assert_eq!(num(&s, three), Some(1));
    assert_eq!(
        fails(&mut s, "snap.annot.delete", json!({"ids": [one]})),
        ErrorCode::NotFound
    );
}

#[test]
fn reorder_by_each_to() {
    let mut s = session();
    let ids: Vec<u64> = (0..4).map(|i| rect(&mut s, f64::from(i), 0.0)).collect();
    let [a, b, c, d] = ids[..] else {
        unreachable!()
    };
    assert_eq!(order(&s), [a, b, c, d]);

    let cases = [
        (json!([a]), json!("front"), vec![b, c, d, a]),
        (json!([a]), json!("back"), vec![a, b, c, d]),
        (json!([b]), json!("forward"), vec![a, c, b, d]),
        (json!([b]), json!("backward"), vec![a, b, c, d]),
        (json!([b]), json!("backward"), vec![b, a, c, d]),
        (json!([a]), json!("back"), vec![a, b, c, d]),
        (json!([a, c]), json!("front"), vec![b, d, a, c]),
        (json!([c, a]), json!(1), vec![b, a, c, d]),
        (json!([d]), json!(0), vec![d, b, a, c]),
        (json!([d]), json!(99), vec![b, a, c, d]),
    ];
    for (ids, to, want) in cases {
        let before = s.snap().clone();
        let n = steps(&s);
        run(&mut s, "snap.annot.reorder", json!({"ids": ids, "to": to}));
        assert_eq!(order(&s), want, "reorder {ids} to {to}");
        assert_eq!(steps(&s), n + 1, "reorder {ids} to {to}");
        let after = s.snap().clone();
        run(&mut s, "snap.undo", json!({}));
        assert_eq!(s.snap(), &before);
        run(&mut s, "snap.redo", json!({}));
        assert_eq!(s.snap(), &after);
    }

    // Already on top: nothing changes and no step is recorded.
    let n = steps(&s);
    run(
        &mut s,
        "snap.annot.reorder",
        json!({"ids": [d], "to": "front"}),
    );
    assert_eq!(steps(&s), n);
    for bad in [json!("top"), json!(-1), json!(1.5)] {
        assert_eq!(
            fails(&mut s, "snap.annot.reorder", json!({"ids": [a], "to": bad})),
            ErrorCode::BadParams
        );
    }
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.reorder",
            json!({"ids": [42], "to": "front"})
        ),
        ErrorCode::NotFound
    );
}

#[test]
fn update_coalesces_and_checks_what_it_is_given() {
    let mut s = session();
    run(
        &mut s,
        "settings.set",
        json!({"key": "snap.remember_default", "value": false}),
    );
    let r = rect(&mut s, 0.0, 0.0);
    let t = run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "text", "geometry": {"origin": {"x": 0, "y": 0}}, "text": "a"}),
    )["id"]
        .as_u64()
        .unwrap();
    let before = s.snap().clone();
    let n = steps(&s);
    for w in 1..=20 {
        let out = run(
            &mut s,
            "snap.annot.update",
            json!({"ids": [r], "geometry": {"rect": {"x": 0, "y": 0, "width": w, "height": 3}}, "coalesce": "resize"}),
        );
        assert!(out.get("remembered").is_none());
    }
    assert_eq!(steps(&s), n + 1);
    assert_eq!(annotation(&s, r)["shape"]["rect"]["width"], 20.0);
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before);

    // Recolor a mixed selection in one step.
    let out = run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [r, t], "style": {"color": "#0000ff"}}),
    );
    assert_eq!(out["remembered"], false);
    assert_eq!(steps(&s), n + 1);
    assert_eq!(annotation(&s, r)["shape"]["style"]["color"]["b"], 1.0);
    assert_eq!(annotation(&s, t)["shape"]["style"]["color"]["b"], 1.0);
    run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [t], "text": "b"}),
    );
    assert_eq!(annotation(&s, t)["shape"]["text"], "b");

    // The same value again records nothing.
    let n = steps(&s);
    run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [t], "text": "b"}),
    );
    assert_eq!(steps(&s), n);

    let bad = [
        json!({"ids": [r], "text": "x"}),
        json!({"ids": [r, t], "geometry": {"origin": {"x": 0, "y": 0}}}),
        json!({"ids": [r], "geometry": {"origin": {"x": 0, "y": 0}}}),
        json!({"ids": [r, t], "style": {"width": 2}}),
        json!({"ids": [r], "style": {"color": "not a color"}}),
        json!({"ids": [r, r], "style": {"width": 2}}),
        json!({"ids": [], "style": {"width": 2}}),
    ];
    for params in bad {
        assert_eq!(
            fails(&mut s, "snap.annot.update", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    assert_eq!(
        fails(
            &mut s,
            "snap.annot.update",
            json!({"ids": [77], "text": "x"})
        ),
        ErrorCode::NotFound
    );
    assert_eq!(steps(&s), n);
}

#[test]
fn remember_as_default_decides_whether_an_edit_changes_the_tool_style() {
    let mut s = session();
    let r = rect(&mut s, 0.0, 0.0);
    let default_width =
        run(&mut s, "settings.get", json!({"key": "snap.style.rect"}))["value"]["width"].clone();
    assert_eq!(default_width, 4.0);

    run(
        &mut s,
        "settings.set",
        json!({"key": "snap.remember_default", "value": false}),
    );
    run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [r], "style": {"width": 9}}),
    );
    let style = run(&mut s, "settings.get", json!({"key": "snap.style.rect"}))["value"].clone();
    assert_eq!(style["width"], 4.0, "off: the tool keeps its style");

    run(
        &mut s,
        "settings.set",
        json!({"key": "snap.remember_default", "value": true}),
    );
    // Only a selected annotation whose style changes teaches its tool.
    run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [r], "style": {"width": 11}}),
    );
    let style = run(&mut s, "settings.get", json!({"key": "snap.style.rect"}))["value"].clone();
    assert_eq!(
        style["width"], 4.0,
        "not selected: the tool keeps its style"
    );
    run(&mut s, "snap.annot.select", json!({"ids": [r]}));
    run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [r], "style": {"width": 11},
               "geometry": {"rect": {"x": 1, "y": 1, "width": 2, "height": 2}}}),
    );
    let style = run(&mut s, "settings.get", json!({"key": "snap.style.rect"}))["value"].clone();
    assert_eq!(style["width"], 4.0, "same style: the tool keeps its style");
    let out = run(
        &mut s,
        "snap.annot.update",
        json!({"ids": [r], "style": {"width": 12, "dash": "dotted"}}),
    );
    assert_eq!(out["remembered"], true);
    let style = run(&mut s, "settings.get", json!({"key": "snap.style.rect"}))["value"].clone();
    assert_eq!(
        (style["width"].clone(), style["dash"].clone()),
        (json!(12.0), json!("dotted"))
    );

    // A new rectangle takes the remembered style; the oval tool is untouched.
    let r2 = rect(&mut s, 1.0, 1.0);
    assert_eq!(annotation(&s, r2)["shape"]["style"]["width"], 12.0);
    let oval = run(&mut s, "settings.get", json!({"key": "snap.style.oval"}))["value"].clone();
    assert_eq!(oval["width"], 4.0);
}

#[test]
fn tool_styles_survive_a_new_session_through_shade_json() {
    let dir = TempDir::new("m3.10-annot").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let open = || {
        Session::new()
            .unwrap()
            .with_config(Config::open_in(&dirs).unwrap())
    };
    let file: PathBuf = dir.path().join("config").join("shade.json");

    let mut s = open();
    let out = run(
        &mut s,
        "snap.tool.style.set",
        json!({"tool": "arrow", "style": {"width": 7, "color": "#3584e4", "path": "curved"}}),
    );
    assert_eq!(out["tool"], "arrow");
    assert_eq!(out["style"]["line"]["width"], 7.0);
    assert_eq!(out["previous"]["line"]["width"], 4.0);
    run(
        &mut s,
        "snap.tool.style.set",
        json!({"tool": "arrow", "style": {"heads": "both"}}),
    );
    run(
        &mut s,
        "snap.tool.style.set",
        json!({"tool": "hide", "style": {"mode": "blur", "strength": 80}}),
    );
    run(&mut s, "snap.tool.set", json!({"tool": "arrow"}));
    drop(s);

    let disk: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(disk["settings"]["snap"]["style"]["arrow"]["path"], "curved");
    assert_eq!(disk["settings"]["snap"]["tool"], "arrow");

    let mut s = open();
    let arrow = run(&mut s, "settings.get", json!({"key": "snap.style.arrow"}));
    assert_eq!(arrow["is_default"], false);
    let v = &arrow["value"];
    assert_eq!(
        (
            v["line"]["width"].clone(),
            v["path"].clone(),
            v["heads"].clone()
        ),
        (json!(7.0), json!("curved"), json!("both"))
    );
    let hide = run(&mut s, "settings.get", json!({"key": "snap.style.hide"}))["value"].clone();
    assert_eq!(
        (hide["mode"].clone(), hide["strength"].clone()),
        (json!("blur"), json!(80.0))
    );
    assert_eq!(
        run(&mut s, "settings.get", json!({"key": "snap.tool"}))["value"],
        "arrow"
    );

    // A hand-edited, broken style reads as the default and is replaced by the next set.
    std::fs::write(
        &file,
        r#"{"settings": {"snap": {"style": {"pen": {"width": "wide", "keep": 1}}}}}"#,
    )
    .unwrap();
    let mut s = open();
    let pen = run(&mut s, "settings.get", json!({"key": "snap.style.pen"}));
    assert_eq!(pen["is_default"], true);
    run(
        &mut s,
        "snap.tool.style.set",
        json!({"tool": "pen", "style": {"width": 3}}),
    );
    let pen = run(&mut s, "settings.get", json!({"key": "snap.style.pen"}))["value"].clone();
    assert_eq!(pen["width"], 3.0);
    run(&mut s, "settings.reset", json!({"key": "snap.style.pen"}));
    assert_eq!(
        run(&mut s, "settings.get", json!({"key": "snap.style.pen"}))["is_default"],
        true
    );
}

#[test]
fn tool_style_set_refuses_bad_styles() {
    let mut s = session();
    let bad = [
        json!({"tool": "pen", "style": {"width": -1}}),
        json!({"tool": "pen", "style": {"dash": "dotted"}}),
        json!({"tool": "select", "style": {}}),
        json!({"tool": "number", "style": {"size": "big"}}),
    ];
    for params in bad {
        assert_eq!(
            fails(&mut s, "snap.tool.style.set", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    assert_eq!(
        fails(
            &mut s,
            "settings.set",
            json!({"key": "snap.style.pen", "value": {"color": "red"}})
        ),
        ErrorCode::BadParams
    );
    assert_eq!(
        run(&mut s, "settings.get", json!({"key": "snap.style.pen"}))["is_default"],
        true
    );
}

#[test]
fn select_is_view_state_and_drops_ids_that_go_away() {
    let mut s = session();
    let a = rect(&mut s, 0.0, 0.0);
    let b = rect(&mut s, 1.0, 0.0);
    let n = steps(&s);
    let dirty = s.snap().dirty();
    let out = run(&mut s, "snap.annot.select", json!({"ids": [b, a]}));
    assert_eq!(out["selection"], json!([b, a]));
    assert_eq!(steps(&s), n, "selecting records nothing");
    assert_eq!(s.snap().dirty(), dirty);
    assert_eq!(
        run(&mut s, "snap.inspect", json!({}))["selection"],
        json!([b, a])
    );

    run(&mut s, "snap.annot.delete", json!({"ids": [a]}));
    assert_eq!(s.snap().selection(), [id(b)]);
    run(&mut s, "snap.undo", json!({})); // the delete
    run(&mut s, "snap.undo", json!({})); // adding b
    assert!(s.snap().selection().is_empty());

    assert_eq!(
        fails(&mut s, "snap.annot.select", json!({"ids": [b]})),
        ErrorCode::NotFound
    );
    assert_eq!(
        fails(&mut s, "snap.annot.select", json!({"ids": [a, a]})),
        ErrorCode::BadParams
    );
    run(&mut s, "snap.annot.select", json!({"ids": [a]}));
    assert_eq!(
        run(&mut s, "snap.annot.select", json!({"ids": []}))["selection"],
        json!([])
    );
}

#[test]
fn a_reused_id_does_not_inherit_the_selection() {
    let mut s = session();
    let a = rect(&mut s, 0.0, 0.0);
    run(&mut s, "snap.annot.select", json!({"ids": [a]}));
    run(&mut s, "snap.undo", json!({}));
    let b = rect(&mut s, 3.0, 3.0);
    assert_eq!(a, b, "the id is reused");
    assert!(s.snap().selection().is_empty());
}

#[test]
fn clear_is_one_step_and_disabled_when_empty() {
    let mut s = session();
    assert_eq!(
        fails(&mut s, "snap.annot.clear", json!({})),
        ErrorCode::Disabled
    );
    let a = rect(&mut s, 0.0, 0.0);
    number(&mut s, 1.0);
    run(&mut s, "snap.annot.select", json!({"ids": [a]}));
    let before = s.snap().document().cloned();
    let n = steps(&s);
    run(&mut s, "snap.annot.clear", json!({}));
    assert!(order(&s).is_empty());
    assert!(s.snap().selection().is_empty());
    assert_eq!(steps(&s), n + 1);
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap().document().cloned(), before);
}

#[test]
fn tool_set_keeps_the_tool_and_returns_its_style() {
    let mut s = session();
    let a = rect(&mut s, 0.0, 0.0);
    run(&mut s, "snap.annot.select", json!({"ids": [a]}));
    let out = run(&mut s, "snap.tool.set", json!({"tool": "select"}));
    assert_eq!(
        (
            out["tool"].clone(),
            out["previous"].clone(),
            out["style"].clone()
        ),
        (json!("select"), json!("select"), Value::Null)
    );
    assert_eq!(
        s.snap().selection(),
        [id(a)],
        "the select tool keeps the selection"
    );

    let out = run(&mut s, "snap.tool.set", json!({"tool": "highlighter"}));
    assert_eq!(out["style"]["width"], 20.0);
    assert!(s.snap().selection().is_empty(), "a drawing tool clears it");
    assert_eq!(
        run(&mut s, "settings.get", json!({"key": "snap.tool"}))["value"],
        "highlighter"
    );
    assert_eq!(
        run(&mut s, "snap.tool.set", json!({"tool": "crop"}))["style"],
        Value::Null
    );
    assert_eq!(
        fails(&mut s, "snap.tool.set", json!({"tool": "lasso"})),
        ErrorCode::BadParams
    );
    assert_eq!(steps(&s), 1, "tools are not on the undo stack");

    // It works with no document open, as on the start screen.
    run(&mut s, "snap.new", json!({}));
    run(&mut s, "snap.tool.set", json!({"tool": "pen"}));
}
