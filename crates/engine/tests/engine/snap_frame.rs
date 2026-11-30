//! Frame settings and Looks through `Session::execute`: each `snap.frame.*.set` as one undo
//! step, coalesced drags, Looks across sessions, and the default Look on new documents.
#![cfg(test)]

use serde_json::{Value, json};
use shade_core::{Color, ErrorCode};
use shade_doc::Document;
use shade_engine::snap::SnapState;
use shade_engine::{Config, History, Session};
use shade_fs::AppDirs;
use shade_fs::testing::TempDir;
use shade_platform::{ClipboardData, Fixture, Platform, RgbaImage};

fn screen() -> RgbaImage {
    RgbaImage::filled(6, 4, Color::from_rgba8(10, 20, 30, 255)).unwrap()
}

fn session_with(config: Config) -> (Session, Fixture) {
    let fixture = Fixture::with_screen(screen());
    let s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture))
        .with_config(config);
    (s, fixture)
}

/// A session with a captured screenshot open and an in-memory config.
fn captured() -> Session {
    let (mut s, _) = session_with(Config::in_memory());
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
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

fn frame(s: &Session) -> Value {
    s.snap().to_json()["frame"].clone()
}

fn white() -> Value {
    json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0})
}

fn red() -> Value {
    json!({"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0})
}

fn gradient() -> Value {
    json!({
        "type": "linear",
        "angle": 45.0,
        "stops": [
            {"offset": 0.0, "color": white()},
            {"offset": 1.0, "color": red()},
        ],
    })
}

/// Runs `id` and checks it is exactly one Doc undo step that undoes and redoes bit for bit.
fn one_exact_step(s: &mut Session, id: &str, params: Value) -> SnapState {
    let before = s.snap().clone();
    let n = steps(s);
    let out = run(s, id, params);
    let after = s.snap().clone();
    assert_ne!(after, before, "{id} changed nothing");
    assert_eq!(out["frame"], after.to_json()["frame"], "{id} result");
    assert_eq!(steps(s), n + 1, "{id} is not one undo step");
    run(s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before, "{id} did not undo exactly");
    run(s, "snap.redo", json!({}));
    assert_eq!(s.snap(), &after, "{id} did not redo exactly");
    after
}

#[test]
fn each_frame_command_is_one_undoable_step() {
    let mut s = captured();
    let cases = [
        (
            "snap.frame.background.set",
            json!({"kind": "solid", "color": red()}),
        ),
        (
            "snap.frame.background.set",
            json!({"kind": "gradient", "gradient": gradient()}),
        ),
        ("snap.frame.padding.set", json!({"percent": 12.5})),
        ("snap.frame.radius.set", json!({"px": 8})),
        (
            "snap.frame.shadow.set",
            json!({"size": 20, "offset": -4, "opacity": 0.5}),
        ),
        (
            "snap.frame.border.set",
            json!({"width": 2, "color": white()}),
        ),
        ("snap.frame.aspect.set", json!({"ratio": "16:9"})),
        ("snap.frame.balance.set", json!({"on": true})),
        ("snap.frame.background.set", json!({"kind": "none"})),
    ];
    for (id, params) in cases {
        one_exact_step(&mut s, id, params);
    }
    let f = frame(&s);
    assert_eq!(f["background"], json!({"kind": "none"}));
    assert_eq!(f["padding"], json!(12.5));
    assert_eq!(f["radius"], json!(8.0));
    assert_eq!(
        f["shadow"],
        json!({"size": 20.0, "offset": -4.0, "opacity": 0.5})
    );
    assert_eq!(f["border"]["width"], json!(2.0));
    assert_eq!(f["aspect"], json!("16:9"));
    assert_eq!(f["balance"], json!(true));
    assert_eq!(s.snap().to_json()["dirty"], true);
}

#[test]
fn shadow_and_border_keep_fields_left_out() {
    let mut s = captured();
    run(
        &mut s,
        "snap.frame.shadow.set",
        json!({"size": 10, "offset": 3, "opacity": 0.2}),
    );
    run(&mut s, "snap.frame.shadow.set", json!({"size": 30}));
    assert_eq!(
        frame(&s)["shadow"],
        json!({"size": 30.0, "offset": 3.0, "opacity": 0.2})
    );
    run(
        &mut s,
        "snap.frame.border.set",
        json!({"width": 1, "color": red()}),
    );
    run(&mut s, "snap.frame.border.set", json!({"width": 4}));
    assert_eq!(frame(&s)["border"], json!({"width": 4.0, "color": red()}));
}

#[test]
fn a_coalesced_drag_is_one_step_and_a_no_op_records_nothing() {
    let mut s = captured();
    let start = steps(&s);
    let before = s.snap().clone();
    for p in 1..=50 {
        run(
            &mut s,
            "snap.frame.padding.set",
            json!({"percent": p, "coalesce": "drag-1"}),
        );
    }
    assert_eq!(steps(&s), start + 1);
    assert_eq!(frame(&s)["padding"], json!(50.0));
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before);
    run(&mut s, "snap.redo", json!({}));

    let n = steps(&s);
    run(&mut s, "snap.frame.padding.set", json!({"percent": 50}));
    run(&mut s, "snap.frame.balance.set", json!({"on": false}));
    assert_eq!(steps(&s), n, "an unchanged value recorded a step");
}

#[test]
fn bad_frame_params_fail_cleanly_and_change_nothing() {
    let mut s = captured();
    let before = s.snap().clone();
    let n = steps(&s);
    for (id, params) in [
        ("snap.frame.padding.set", json!({"percent": 101})),
        ("snap.frame.padding.set", json!({"percent": -1})),
        ("snap.frame.radius.set", json!({"px": 1e300})),
        ("snap.frame.shadow.set", json!({"size": 1, "opacity": 2})),
        ("snap.frame.shadow.set", json!({"size": 1, "offset": 99999})),
        ("snap.frame.border.set", json!({"width": -1})),
        ("snap.frame.aspect.set", json!({"ratio": "16:0"})),
        ("snap.frame.aspect.set", json!({"ratio": "wide"})),
        ("snap.frame.balance.set", json!({"on": "yes"})),
        ("snap.frame.background.set", json!({"kind": "solid"})),
        (
            "snap.frame.background.set",
            json!({"kind": "none", "color": red()}),
        ),
        (
            "snap.frame.background.set",
            json!({"kind": "solid", "color": red(), "gradient": gradient()}),
        ),
        ("snap.frame.background.set", json!({"kind": "gradient"})),
        (
            "snap.frame.background.set",
            json!({"kind": "gradient", "gradient": {"type": "linear", "angle": 0, "stops": []}}),
        ),
        ("snap.frame.background.set", json!({"kind": "image"})),
        (
            "snap.frame.background.set",
            json!({"kind": "image", "image": "not base64!"}),
        ),
        ("snap.frame.background.set", json!({"kind": "plaid"})),
    ] {
        assert_eq!(
            fails(&mut s, id, params.clone()),
            ErrorCode::BadParams,
            "{id} {params}"
        );
    }
    assert_eq!(s.snap(), &before);
    assert_eq!(steps(&s), n);
}

#[test]
fn frame_commands_are_disabled_with_no_document() {
    let (mut s, _) = session_with(Config::in_memory());
    for (id, params) in [
        ("snap.frame.padding.set", json!({"percent": 5})),
        ("snap.frame.background.set", json!({"kind": "none"})),
        ("snap.look.apply", json!({"name": "x"})),
        ("snap.look.save", json!({"name": "x"})),
    ] {
        assert_eq!(fails(&mut s, id, params), ErrorCode::Disabled, "{id}");
    }
    assert_eq!(run(&mut s, "snap.look.list", json!({}))["looks"], json!([]));
}

#[test]
fn an_image_background_comes_from_base64_or_a_file() {
    let dir = TempDir::new("m3.11-frame-bg").unwrap();
    let png = RgbaImage::filled(2, 2, Color::WHITE)
        .unwrap()
        .to_png()
        .unwrap();
    let path = dir.path().join("bg.png");
    std::fs::write(&path, &png).unwrap();
    let mut s = captured();

    one_exact_step(
        &mut s,
        "snap.frame.background.set",
        json!({"kind": "image", "path": path.to_string_lossy()}),
    );
    assert_eq!(frame(&s)["background"]["kind"], "image");
    let embedded = frame(&s)["background"]["image"].clone();

    run(&mut s, "snap.frame.background.set", json!({"kind": "none"}));
    one_exact_step(
        &mut s,
        "snap.frame.background.set",
        json!({"kind": "image", "image": embedded}),
    );

    let shade = dir.path().join("doc.shade");
    let doc = Document::new(screen()).unwrap();
    std::fs::write(&shade, doc.to_shade().unwrap()).unwrap();
    for params in [
        json!({"kind": "image", "path": shade.to_string_lossy()}),
        json!({"kind": "image", "path": dir.path().join("missing.png").to_string_lossy()}),
        json!({"kind": "image", "image": embedded, "path": path.to_string_lossy()}),
    ] {
        assert!(s.execute("snap.frame.background.set", params).is_err());
    }
}

fn open_dirs(dirs: &AppDirs) -> (Session, Fixture) {
    session_with(Config::open_in(dirs).unwrap())
}

#[test]
fn looks_save_list_apply_and_delete_across_sessions() {
    let dir = TempDir::new("m3.11-looks").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let framed;
    {
        let (mut s, _) = open_dirs(&dirs);
        run(&mut s, "snap.capture", json!({"mode": "screen"}));
        run(
            &mut s,
            "snap.frame.background.set",
            json!({"kind": "gradient", "gradient": gradient()}),
        );
        run(&mut s, "snap.frame.padding.set", json!({"percent": 10}));
        run(&mut s, "snap.frame.radius.set", json!({"px": 12}));
        framed = frame(&s);
        let saved = run(&mut s, "snap.look.save", json!({"name": " Ocean "}));
        assert_eq!(saved["name"], "Ocean");
        assert_eq!(saved["replaced"], false);
        assert_eq!(saved["frame"], framed);

        // Saving over it needs confirm; nothing changes without it.
        run(&mut s, "snap.frame.radius.set", json!({"px": 2}));
        assert_eq!(
            fails(&mut s, "snap.look.save", json!({"name": "ocean"})),
            ErrorCode::NeedsConfirm
        );
        run(&mut s, "snap.frame.radius.set", json!({"px": 12}));
        run(&mut s, "snap.look.save", json!({"name": "Plain"}));
    }
    let text = std::fs::read_to_string(dirs.config_file()).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["looks"]["items"][0]["name"], "Ocean");
    {
        let (mut s, _) = open_dirs(&dirs);
        let list = run(&mut s, "snap.look.list", json!({}));
        let names: Vec<&str> = list["looks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Ocean", "Plain"]);
        assert_eq!(list["looks"][0]["frame"], framed);

        run(&mut s, "snap.capture", json!({"mode": "screen"}));
        let before = s.snap().clone();
        let n = steps(&s);
        let out = run(&mut s, "snap.look.apply", json!({"name": "OCEAN"}));
        assert_eq!(out["look"], "Ocean");
        assert_eq!(frame(&s), framed);
        assert_eq!(steps(&s), n + 1);
        run(&mut s, "snap.undo", json!({}));
        assert_eq!(s.snap(), &before);
        assert_eq!(
            fails(&mut s, "snap.look.apply", json!({"name": "Nope"})),
            ErrorCode::NotFound
        );

        assert_eq!(
            fails(&mut s, "snap.look.delete", json!({"name": "Ocean"})),
            ErrorCode::NeedsConfirm
        );
        assert_eq!(
            run(&mut s, "snap.look.list", json!({}))["looks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let out = run(
            &mut s,
            "snap.look.delete",
            json!({"name": "ocean", "confirm": true}),
        );
        assert_eq!(out["deleted"], "Ocean");
        assert_eq!(
            fails(
                &mut s,
                "snap.look.delete",
                json!({"name": "ocean", "confirm": true})
            ),
            ErrorCode::NotFound
        );
    }
    let (mut s, _) = open_dirs(&dirs);
    let list = run(&mut s, "snap.look.list", json!({}));
    assert_eq!(list["looks"].as_array().unwrap().len(), 1);
    assert_eq!(list["looks"][0]["name"], "Plain");
}

#[test]
fn a_capture_with_a_default_look_comes_out_framed() {
    let dir = TempDir::new("m3.11-default-look").unwrap();
    let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
    let (mut s, _first) = open_dirs(&dirs);
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    let unframed = frame(&s);
    run(
        &mut s,
        "snap.frame.background.set",
        json!({"kind": "solid", "color": red()}),
    );
    run(&mut s, "snap.frame.padding.set", json!({"percent": 8}));
    let framed = frame(&s);
    run(&mut s, "snap.look.save", json!({"name": "Brand"}));
    run(
        &mut s,
        "settings.set",
        json!({"key": "snap.default_look", "value": "brand"}),
    );
    run(&mut s, "snap.new", json!({}));

    // In a new session too: the Look and the setting are in the file.
    let (mut s, fixture) = open_dirs(&dirs);
    let n = steps(&s);
    let out = run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(out["frame"], framed);
    assert_eq!(steps(&s), n + 1, "the Look is part of the capture step");
    let list = run(&mut s, "snap.look.list", json!({}));
    assert_eq!(list["default_look"], "brand");
    assert_eq!(list["looks"][0]["default"], true);

    // The clipboard copy after capture is the raw shot; framing is applied on export.
    assert_eq!(fixture.clipboard(), Some(ClipboardData::Image(screen())));

    // Paste and open of a plain image take the Look; a .shade keeps its own frame.
    fixture.set_clipboard(Some(ClipboardData::Image(screen())));
    assert_eq!(run(&mut s, "snap.paste", json!({}))["frame"], framed);
    let png = dir.path().join("shot.png");
    std::fs::write(&png, screen().to_png().unwrap()).unwrap();
    assert_eq!(
        run(&mut s, "snap.open", json!({"path": png.to_string_lossy()}))["frame"],
        framed
    );
    let shade = dir.path().join("doc.shade");
    std::fs::write(&shade, Document::new(screen()).unwrap().to_shade().unwrap()).unwrap();
    assert_eq!(
        run(
            &mut s,
            "snap.open",
            json!({"path": shade.to_string_lossy()})
        )["frame"],
        unframed
    );
    fixture.set_clipboard(Some(ClipboardData::Files(vec![shade.clone()])));
    assert_eq!(run(&mut s, "snap.paste", json!({}))["frame"], unframed);
    fixture.set_clipboard(Some(ClipboardData::Files(vec![png.clone()])));
    assert_eq!(run(&mut s, "snap.paste", json!({}))["frame"], framed);

    // A default naming no Look frames nothing.
    run(
        &mut s,
        "snap.look.delete",
        json!({"name": "Brand", "confirm": true}),
    );
    assert_eq!(
        run(&mut s, "snap.capture", json!({"mode": "screen"}))["frame"],
        unframed
    );
}
