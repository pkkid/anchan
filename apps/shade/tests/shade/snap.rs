//! The M3 exit check: `shade snap --area` from a shortcut reaches the running Shade, which
//! captures with the default Look, and an annotation and `snap.copy` there leave the framed,
//! annotated image on the clipboard. `shade run snap.export` headless on the same document
//! as a `.shade` file then gives the same pixels as `snap.save`, byte for byte.
//!
//! After an intended change to the rendered output, regenerate the golden PNG with
//! `SHADE_BLESS=1 cargo test -p shade --test shade snap::`, then look at it. Without
//! `SHADE_BLESS` the test only compares.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shade_engine::{Platform, Session};
use shade_platform::{Fixture, RgbaImage};

use crate::support::{Home, TestResult};

/// The screen: 64 x 48, a gradient so a wrong crop, offset or scale shows.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;

/// The frame of the "Exit" Look: every frame setting differs from the default.
fn look_steps() -> Vec<(&'static str, Value)> {
    let teal = json!({"r": 0.1, "g": 0.6, "b": 0.55, "a": 1.0});
    let white = json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0});
    vec![
        ("snap.frame.padding.set", json!({"percent": 25})),
        (
            "snap.frame.background.set",
            json!({"kind": "solid", "color": teal}),
        ),
        ("snap.frame.radius.set", json!({"px": 4})),
        ("snap.frame.border.set", json!({"width": 2, "color": white})),
        (
            "snap.frame.shadow.set",
            json!({"size": 3, "offset": 2, "opacity": 0.5}),
        ),
    ]
}

/// The annotations: an arrow and a rectangle (text and numbers render in later stories).
fn annotations() -> Vec<Value> {
    vec![
        json!({"kind": "arrow", "geometry": {"start": {"x": 6, "y": 42}, "end": {"x": 54, "y": 8}}}),
        json!({"kind": "rect", "geometry": {"rect": {"x": 8, "y": 8, "width": 24, "height": 18}}}),
    ]
}

fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("shade")
        .join("golden")
        .join("snap-exit.png")
}

/// Writes the screen PNG into the home dir and returns its path.
fn screen(home: &Home) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut rgba = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let r = u8::try_from(x * 255 / (WIDTH - 1))?;
            let g = u8::try_from(y * 255 / (HEIGHT - 1))?;
            rgba.extend([r, g, 0x80, 0xff]);
        }
    }
    let path = home.dir.path().join("screen-M3.21.png");
    std::fs::write(&path, RgbaImage::new(WIDTH, HEIGHT, rgba)?.to_png()?)?;
    Ok(path)
}

fn text(path: &Path) -> Result<&str, Box<dyn std::error::Error>> {
    Ok(path.to_str().ok_or("temp path is not UTF-8")?)
}

/// Writes `steps` as a script in the home dir and returns its path.
fn script(
    home: &Home,
    name: &str,
    steps: &[(&str, Value)],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut lines = String::new();
    for (id, params) in steps {
        lines.push_str(&json!({"id": id, "params": params}).to_string());
        lines.push('\n');
    }
    let path = home.dir.path().join(name);
    std::fs::write(&path, lines)?;
    Ok(path)
}

/// `request` through the control channel, failing the test unless it is ok.
fn ok(home: &Home, id: &str, params: Value) -> Result<Value, Box<dyn std::error::Error>> {
    let reply = home.request(id, params)?;
    if reply["ok"] != true {
        return Err(format!("{id}: {reply}").into());
    }
    Ok(reply["result"].clone())
}

/// The decoded pixels of a PNG file.
fn pixels(path: &Path) -> Result<RgbaImage, Box<dyn std::error::Error>> {
    Ok(RgbaImage::from_png(&std::fs::read(path)?)?)
}

/// The parts of `snap.inspect` that make up the document itself.
fn document_of(state: &Value) -> Value {
    json!({
        "width": state["width"],
        "height": state["height"],
        "rotation": state["rotation"],
        "crop": state["crop"],
        "frame": state["frame"],
        "annotations": state["annotations"],
    })
}

#[test]
fn a_forwarded_snap_area_copies_the_framed_annotated_image_and_export_matches_save() -> TestResult {
    let home = Home::new("M3.21-snap")?;
    let screen = screen(&home)?;

    // The default Look, made through commands in a headless run that shares shade.json.
    let mut steps = vec![("snap.open", json!({"path": text(&screen)?}))];
    steps.extend(look_steps());
    steps.push(("snap.look.save", json!({"name": "Exit"})));
    steps.push((
        "settings.set",
        json!({"key": "snap.default_look", "value": "Exit"}),
    ));
    let look = home.run(&["run", text(&script(&home, "look.jsonl", &steps)?)?])?;
    assert_eq!(look.code, Some(0), "{}{}", look.stdout, look.stderr);
    let look_frame = look.lines()?[steps.len() - 2]["result"]["frame"].clone();

    let mut primary = home.spawn(&["serve", "--screen", text(&screen)?])?;
    assert_eq!(
        primary.first["result"]["serving"], true,
        "{}",
        primary.first
    );

    // The shortcut line forwards `snap.capture { mode: area }` and prints the envelope.
    let snap = home.run(&["snap", "--area"])?;
    assert_eq!(snap.code, Some(0), "{}", snap.stderr);
    let captured = snap.json()?;
    assert_eq!(captured["ok"], true, "{captured}");
    assert_eq!(captured["result"]["width"], WIDTH);
    assert_eq!(captured["result"]["height"], HEIGHT);
    assert_eq!(captured["result"]["frame"], look_frame, "the default Look");
    assert_eq!(captured["result"]["after"]["copied"], true, "{captured}");

    for annotation in annotations() {
        ok(&home, "snap.annot.add", annotation)?;
    }
    let copied = ok(&home, "snap.copy", json!({}))?;
    assert_eq!(copied["copied"], "image", "{copied}");
    let saved = ok(&home, "snap.save", json!({}))?;
    let save_path = PathBuf::from(saved["saved"]["path"].as_str().ok_or("no saved path")?);
    assert!(
        save_path.starts_with(home.dir.path().join("pictures").join("Screenshots")),
        "{save_path:?}"
    );
    let state = ok(&home, "snap.inspect", json!({}))?;
    assert_eq!(state["annotations"].as_array().map(Vec::len), Some(2));

    // The Fixture clipboard holds the framed, annotated pixels: paste them back into a
    // document with no frame (no default Look) and export that as is.
    ok(
        &home,
        "settings.set",
        json!({"key": "snap.default_look", "value": ""}),
    )?;
    let pasted = ok(&home, "snap.paste", json!({}))?;
    assert_eq!(pasted["width"], copied["width"], "{pasted}");
    assert_eq!(pasted["height"], copied["height"], "{pasted}");
    let clip_path = home.dir.path().join("clipboard-M3.21.png");
    ok(&home, "snap.export", json!({"path": text(&clip_path)?}))?;
    ok(&home, "app.quit", json!({}))?;
    assert_eq!(primary.wait()?, Some(0));

    let saved_image = pixels(&save_path)?;
    assert_eq!(saved_image.width(), copied["width"]);
    assert!(
        pixels(&clip_path)? == saved_image,
        "the clipboard holds what Save wrote"
    );
    // The frame grew the image, and the annotations drew on it.
    assert!(saved_image.width() > WIDTH && saved_image.height() > HEIGHT);

    // The same document as a `.shade` file: replay the steps on an in-process session over
    // the same screen, check it matches the primary's document, and write it.
    let mut session = Session::new()
        .map_err(|e| e.message)?
        .with_platform(Platform::fixture(&Fixture::from_screen_file(&screen)?));
    let mut replay = vec![("snap.capture", json!({"mode": "area"}))];
    replay.extend(look_steps());
    for annotation in annotations() {
        replay.push(("snap.annot.add", annotation));
    }
    for (id, params) in replay {
        let envelope = session.execute_envelope(id, params);
        assert!(envelope.is_ok(), "{id}: {:?}", envelope);
    }
    let replayed = session.execute_envelope("snap.inspect", json!({}));
    let replayed = serde_json::to_value(&replayed)?;
    assert_eq!(
        document_of(&replayed["result"]),
        document_of(&state),
        "the replay is the primary's document"
    );
    let shade_file = home.dir.path().join("exit-M3.21.shade");
    let doc = session.snap().document().ok_or("no document")?;
    std::fs::write(&shade_file, doc.to_shade()?)?;

    // `shade run` headless, in a process of its own: open the `.shade` file and export it.
    let export_path = home.dir.path().join("export-M3.21.png");
    let export = home.run(&[
        "run",
        text(&script(
            &home,
            "export.jsonl",
            &[
                ("snap.open", json!({"path": text(&shade_file)?})),
                ("snap.export", json!({"path": text(&export_path)?})),
            ],
        )?)?,
    ])?;
    assert_eq!(export.code, Some(0), "{}{}", export.stdout, export.stderr);
    assert!(
        std::fs::read(&export_path)? == std::fs::read(&save_path)?,
        "snap.export of the .shade file is byte for byte what snap.save wrote"
    );

    let golden = golden_path();
    if std::env::var_os("SHADE_BLESS").is_some_and(|v| v == "1") {
        std::fs::write(&golden, std::fs::read(&save_path)?)?;
    }
    let want = RgbaImage::from_png(&std::fs::read(&golden).map_err(|e| {
        format!(
            "{}: {e} (run with SHADE_BLESS=1 to create it)",
            golden.display()
        )
    })?)?;
    assert!(
        saved_image == want,
        "the saved image differs from {}",
        golden.display()
    );
    Ok(())
}

#[test]
fn snap_open_forwards_an_absolute_path_and_snap_alone_forwards_app_open() -> TestResult {
    let home = Home::new("M3.21-open")?;
    let screen = screen(&home)?;
    let _primary = home.spawn(&["serve", "--screen", text(&screen)?])?;

    // A relative path is made absolute in the shortcut's own working dir.
    let out = home
        .command(&["snap", "--open", "screen-M3.21.png"])
        .current_dir(home.dir.path())
        .output()?;
    assert_eq!(out.status.code(), Some(0));
    let opened: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(opened["ok"], true, "{opened}");
    let path = PathBuf::from(opened["result"]["path"].as_str().ok_or("no path")?);
    assert!(path.is_absolute(), "{opened}");
    // The working dir may resolve through a symlink (macOS `/var` is `/private/var`).
    assert_eq!(path.canonicalize()?, screen.canonicalize()?);
    assert_eq!(opened["result"]["width"], WIDTH);

    // `shade snap` alone is `app.open { tool: snap }`, which a headless primary refuses.
    let alone = home.run(&["snap"])?;
    assert_eq!(alone.code, Some(1));
    let direct = home.request("app.open", json!({"tool": "snap"}))?;
    assert_eq!(alone.json()?, direct);
    Ok(())
}

#[test]
fn snap_delay_waits_on_the_primary_clock() -> TestResult {
    let home = Home::new("M3.21-delay")?;
    let screen = screen(&home)?;
    let _primary = home.spawn(&["serve", "--screen", text(&screen)?])?;
    let started = Instant::now();
    let snap = home.run(&["snap", "--screen", "--delay", "0.3", "--pointer"])?;
    assert_eq!(snap.code, Some(0), "{}", snap.stderr);
    assert_eq!(snap.json()?["result"]["width"], WIDTH);
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "the primary runs on the system clock"
    );
    Ok(())
}

#[test]
fn bad_snap_flag_combinations_exit_with_code_2() -> TestResult {
    let home = Home::new("M3.21-usage")?;
    for args in [
        &["snap", "--area", "--window"][..],
        &["snap", "--open", "a.png", "--screen"],
        &["snap", "--open", "a.png", "--delay", "3"],
        &["snap", "--delay", "3"],
        &["snap", "--area", "--delay", "-2"],
        &["snap", "--area", "--bogus"],
    ] {
        let out = home.run(args)?;
        assert_eq!(out.code, Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", out.stdout);
        assert!(out.stderr.contains("Usage:"), "{args:?}: {}", out.stderr);
    }
    Ok(())
}
