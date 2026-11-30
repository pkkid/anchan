//! Snap output through `Session::execute`: render, export, save and copy, all through the one
//! renderer.
#![cfg(test)]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use base64::Engine as _;
use serde_json::{Value, json};
use shade_core::{ErrorCode, ManualClock};
use shade_engine::Session;
use shade_fs::testing::TempDir;
use shade_platform::{ClipboardData, Fixture, Platform, RgbaImage, Service};

/// A 6 x 4 screen where every pixel differs, with a translucent top row.
fn screen() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..4u8 {
        for x in 0..6u8 {
            let a = if y == 0 { 160 } else { 255 };
            px.extend_from_slice(&[x * 40, y * 60, 100, a]);
        }
    }
    RgbaImage::new(6, 4, px).unwrap()
}

/// 2026-11-29 14:03:22 UTC.
const NOW: u64 = 1_795_961_002;

fn session() -> (Session, Fixture) {
    let fixture = Fixture::with_screen(screen());
    let clock = Arc::new(ManualClock::default());
    clock.set(UNIX_EPOCH + Duration::from_secs(NOW));
    let s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture))
        .with_clock(clock);
    (s, fixture)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

fn decode(path: &Path) -> RgbaImage {
    RgbaImage::from_png(&std::fs::read(path).unwrap()).unwrap()
}

fn write_png(path: &Path, image: &RgbaImage) {
    std::fs::write(path, image.to_png().unwrap()).unwrap();
}

/// Opens [`screen`] from a PNG in `dir` and gives it a padded solid frame, so the render
/// differs from the source.
fn framed_doc(s: &mut Session, dir: &Path) -> PathBuf {
    let src = dir.join("shot.png");
    write_png(&src, &screen());
    run(s, "snap.open", json!({ "path": src }));
    run(
        s,
        "snap.frame.background.set",
        json!({ "kind": "solid", "color": {"r": 0.125, "g": 0.1875, "b": 0.25, "a": 1.0} }),
    );
    run(s, "snap.frame.padding.set", json!({ "percent": 50 }));
    src
}

#[test]
fn export_and_save_give_the_same_pixels() {
    let tmp = TempDir::new("m3.12-export-save").unwrap();
    let (mut s, _) = session();
    let src = framed_doc(&mut s, tmp.path());
    assert_eq!(run(&mut s, "snap.inspect", json!({}))["dirty"], true);

    let out = tmp.path().join("out.png");
    let exported = run(&mut s, "snap.export", json!({ "path": out }));
    assert_eq!(exported["saved"]["format"], "png");
    assert_eq!(exported["dirty"], false);
    assert_eq!(exported["path"], json!(out.to_string_lossy()));
    let export_px = decode(&out);
    assert!(export_px.width() > 6, "the frame is in the export");

    // Save goes to the document's file, which is now the export; save into the original too.
    let mut s2 = session().0;
    framed_doc(&mut s2, tmp.path());
    let saved = run(&mut s2, "snap.save", json!({}));
    assert_eq!(saved["saved"]["path"], json!(src.to_string_lossy()));
    assert_eq!(saved["dirty"], false);
    assert_eq!(decode(&src), export_px);

    // And a capture saved into the Screenshots folder.
    let shots = tmp.path().join("Pictures").join("Screenshots");
    let (s3, _) = session();
    let mut s3 = s3.with_save_dir(&shots);
    run(&mut s3, "snap.capture", json!({ "mode": "screen" }));
    run(
        &mut s3,
        "snap.frame.background.set",
        json!({ "kind": "solid", "color": {"r": 0.125, "g": 0.1875, "b": 0.25, "a": 1.0} }),
    );
    run(&mut s3, "snap.frame.padding.set", json!({ "percent": 50 }));
    let saved = run(&mut s3, "snap.save", json!({}));
    let path = shots.join("Screenshot 2026-11-29 14-03-22.png");
    assert_eq!(saved["saved"]["path"], json!(path.to_string_lossy()));
    assert_eq!(decode(&path), export_px);
}

#[test]
fn save_names_new_files_and_then_reuses_the_document_file() {
    let tmp = TempDir::new("m3.12-save-names").unwrap();
    let (mut s, _) = session();
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    assert_eq!(
        fails(&mut s, "snap.save", json!({})),
        ErrorCode::Unsupported,
        "no save dir"
    );

    let (s, _) = session();
    let mut s = s.with_save_dir(tmp.path());
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    let first = run(&mut s, "snap.save", json!({}))["saved"]["path"].clone();
    // Saving again rewrites the same file.
    run(&mut s, "snap.rotate", json!({ "quarter_turns": 1 }));
    let again = run(&mut s, "snap.save", json!({}))["saved"]["path"].clone();
    assert_eq!(first, again);
    assert_eq!(decode(Path::new(again.as_str().unwrap())).width(), 4);
    // A second capture in the same second gets a new name.
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    let second = run(&mut s, "snap.save", json!({}))["saved"]["path"].clone();
    assert_eq!(
        second,
        json!(
            tmp.path()
                .join("Screenshot 2026-11-29 14-03-22 (2).png")
                .to_string_lossy()
        )
    );
}

#[test]
fn save_never_replaces_a_file_another_app_changed() {
    let tmp = TempDir::new("m3.12-save-changed").unwrap();
    let (mut s, _) = session();
    let src = framed_doc(&mut s, tmp.path());
    std::fs::write(&src, b"edited elsewhere").unwrap();
    let err = s.execute("snap.save", json!({})).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(err.message.contains("changed on disk"), "{}", err.message);
    assert_eq!(std::fs::read(&src).unwrap(), b"edited elsewhere");
    assert_eq!(run(&mut s, "snap.inspect", json!({}))["dirty"], true);

    // After a save as, saving again goes to the new file, which it knows.
    let out = tmp.path().join("mine.png");
    run(&mut s, "snap.export", json!({ "path": out }));
    run(&mut s, "snap.rotate", json!({ "quarter_turns": 1 }));
    run(&mut s, "snap.save", json!({}));
    std::fs::write(&out, b"edited elsewhere").unwrap();
    run(&mut s, "snap.rotate", json!({ "quarter_turns": 1 }));
    assert_eq!(fails(&mut s, "snap.save", json!({})), ErrorCode::Io);
}

#[test]
fn a_shade_document_saves_as_a_document() {
    let tmp = TempDir::new("m3.12-save-shade").unwrap();
    let (mut s, _) = session();
    let path = tmp.path().join("doc.shade");
    let doc = shade_doc::Document::new(screen()).unwrap();
    std::fs::write(&path, doc.to_shade().unwrap()).unwrap();
    run(&mut s, "snap.open", json!({ "path": path }));
    run(&mut s, "snap.frame.padding.set", json!({ "percent": 10 }));
    let saved = run(&mut s, "snap.save", json!({}));
    assert_eq!(saved["saved"]["format"], "shade");
    let back = shade_doc::Document::from_shade(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(back.frame().padding.get(), 10.0);
}

#[test]
fn copy_puts_the_render_on_the_clipboard() {
    let tmp = TempDir::new("m3.12-copy").unwrap();
    let (mut s, fixture) = session();
    framed_doc(&mut s, tmp.path());
    let out = tmp.path().join("out.png");
    run(&mut s, "snap.export", json!({ "path": out }));
    let export_px = decode(&out);

    let copied = run(&mut s, "snap.copy", json!({}));
    assert_eq!(copied["copied"], "image");
    assert_eq!(
        fixture.clipboard(),
        Some(ClipboardData::Image(export_px.clone()))
    );

    let copied = run(&mut s, "snap.copy", json!({ "as_file": true }));
    assert_eq!(copied["copied"], "file");
    let Some(ClipboardData::Files(files)) = fixture.clipboard() else {
        panic!("no files on the clipboard");
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file_name().unwrap(), "out.png");
    assert_eq!(decode(&files[0]), export_px);
    // Each copy is a new file; an earlier one is never replaced.
    run(&mut s, "snap.copy", json!({ "as_file": true }));
    let Some(ClipboardData::Files(again)) = fixture.clipboard() else {
        panic!("no files on the clipboard");
    };
    assert_eq!(again[0].file_name().unwrap(), "out.png");
    assert_ne!(again[0], files[0]);
    assert!(files[0].exists());
    std::fs::remove_file(&files[0]).unwrap();
    std::fs::remove_file(&again[0]).unwrap();
}

#[test]
fn export_replaces_only_with_confirm() {
    let tmp = TempDir::new("m3.12-confirm").unwrap();
    let (mut s, _) = session();
    framed_doc(&mut s, tmp.path());
    let out = tmp.path().join("taken.png");
    std::fs::write(&out, b"keep me").unwrap();
    let err = s
        .execute("snap.export", json!({ "path": out }))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NeedsConfirm);
    assert_eq!(std::fs::read(&out).unwrap(), b"keep me");
    run(
        &mut s,
        "snap.export",
        json!({ "path": out, "confirm": true }),
    );
    assert!(decode(&out).width() > 6);
}

#[test]
fn export_formats_and_scales() {
    let tmp = TempDir::new("m3.12-formats").unwrap();
    let (mut s, _) = session();
    framed_doc(&mut s, tmp.path());
    let one = tmp.path().join("one.png");
    run(&mut s, "snap.export", json!({ "path": one }));
    let base = decode(&one);
    let two = tmp.path().join("two.png");
    run(&mut s, "snap.export", json!({ "path": two, "scale": 2 }));
    assert_eq!(decode(&two).width(), base.width() * 2);
    let half = tmp.path().join("half.png");
    run(&mut s, "snap.export", json!({ "path": half, "scale": 0.5 }));
    assert_eq!(
        decode(&half).width(),
        (f64::from(base.width()) * 0.5).round() as u32
    );

    let webp = tmp.path().join("a.webp");
    let r = run(&mut s, "snap.export", json!({ "path": webp }));
    assert_eq!(r["format"], "webp");
    let bytes = std::fs::read(&webp).unwrap();
    let mut d = image_webp::WebPDecoder::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(d.dimensions(), (base.width(), base.height()));
    let mut buf = vec![0; d.output_buffer_size().unwrap()];
    d.read_image(&mut buf).unwrap();
    assert_eq!(buf, base.pixels(), "WebP is lossless");

    let jpeg = tmp.path().join("b.jpeg");
    let r = run(
        &mut s,
        "snap.export",
        json!({ "path": jpeg, "quality": 80 }),
    );
    assert_eq!(r["format"], "jpeg");
    assert!(
        std::fs::read(&jpeg)
            .unwrap()
            .starts_with(&[0xFF, 0xD8, 0xFF])
    );
    // `format` wins over the extension.
    let odd = tmp.path().join("c.png");
    run(
        &mut s,
        "snap.export",
        json!({ "path": odd, "format": "jpeg" }),
    );
    assert!(
        std::fs::read(&odd)
            .unwrap()
            .starts_with(&[0xFF, 0xD8, 0xFF])
    );
    // A path with no extension takes its format from `format` (the Save as… chooser's case).
    let bare = tmp.path().join("out");
    let r = run(
        &mut s,
        "snap.export",
        json!({ "path": bare, "format": "webp" }),
    );
    assert_eq!(r["format"], "webp");
    let bytes = std::fs::read(&bare).unwrap();
    assert_eq!(&bytes[8..12], b"WEBP");

    for bad in [
        json!({ "path": tmp.path().join("x.gif") }),
        json!({ "path": tmp.path().join("x.png"), "scale": 0 }),
        json!({ "path": tmp.path().join("x.png"), "scale": 100 }),
        json!({ "path": tmp.path().join("x.jpg"), "quality": 0 }),
        json!({ "path": tmp.path().join("x.png"), "format": "gif" }),
    ] {
        assert_eq!(
            fails(&mut s, "snap.export", bad.clone()),
            ErrorCode::BadParams,
            "{bad}"
        );
    }
    assert!(!tmp.path().join("x.png").exists());
}

#[test]
fn render_returns_or_writes_a_png() {
    let tmp = TempDir::new("m3.12-render").unwrap();
    let (mut s, _) = session();
    framed_doc(&mut s, tmp.path());
    let out = tmp.path().join("out.png");
    run(&mut s, "snap.export", json!({ "path": out }));
    let export_px = decode(&out);

    let r = run(&mut s, "snap.render", json!({}));
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["png"].as_str().unwrap())
        .unwrap();
    assert_eq!(RgbaImage::from_png(&png).unwrap(), export_px);
    assert_eq!(r["width"], export_px.width());
    let place = shade_engine::output::placement(s.snap().document().unwrap(), 1.0).unwrap();
    assert_eq!(r["transform"], json!(place.source_to_output));
    assert_eq!(r["transform"].as_array().map(Vec::len), Some(6));

    let path = tmp.path().join("preview.png");
    let r = run(&mut s, "snap.render", json!({ "path": path, "scale": 2 }));
    assert_eq!(r["path"], json!(path.to_string_lossy()));
    assert!(r.get("png").is_none());
    assert_eq!(decode(&path).width(), export_px.width() * 2);
    assert_eq!(
        fails(&mut s, "snap.render", json!({ "path": path })),
        ErrorCode::BadParams,
        "render never replaces a file"
    );
}

#[test]
fn output_needs_a_document() {
    let (mut s, _) = session();
    for (id, params) in [
        ("snap.render", json!({})),
        ("snap.export", json!({ "path": "/nowhere/x.png" })),
        ("snap.save", json!({})),
        ("snap.copy", json!({})),
        ("snap.upload", json!({})),
        ("snap.open_with", json!({})),
    ] {
        assert_eq!(fails(&mut s, id, params), ErrorCode::Disabled, "{id}");
    }
}

#[test]
fn capture_saves_when_asked() {
    let tmp = TempDir::new("m3.12-after-save").unwrap();
    let (s, _) = session();
    let mut s = s.with_save_dir(tmp.path());
    run(
        &mut s,
        "settings.set",
        json!({ "key": "snap.after_capture.save", "value": true }),
    );
    let r = run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    assert_eq!(r["after"]["saved"], true);
    let path = tmp.path().join("Screenshot 2026-11-29 14-03-22.png");
    assert_eq!(r["after"]["save_path"], json!(path.to_string_lossy()));
    assert_eq!(decode(&path), screen());
    let state = run(&mut s, "snap.inspect", json!({}));
    assert_eq!(state["dirty"], false);
    assert_eq!(state["path"], json!(path.to_string_lossy()));

    // Without a save dir the capture still succeeds and reports why it did not save.
    let (mut s, _) = session();
    run(
        &mut s,
        "settings.set",
        json!({ "key": "snap.after_capture.save", "value": true }),
    );
    let r = run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    assert_eq!(r["after"]["saved"], false);
    assert!(r["after"]["save_error"].is_string());
    assert_eq!(r["open"], true);
}

#[test]
fn upload_runs_the_command_and_copies_its_output() {
    let tmp = TempDir::new("m3.12-upload").unwrap();
    let (mut s, fixture) = session();
    framed_doc(&mut s, tmp.path());
    let out = tmp.path().join("out.png");
    run(&mut s, "snap.export", json!({ "path": out }));
    let export_px = decode(&out);
    assert_eq!(
        fails(&mut s, "snap.upload", json!({})),
        ErrorCode::Disabled,
        "no upload command"
    );
    run(
        &mut s,
        "settings.set",
        json!({ "key": "snap.upload_command", "value": "up --public" }),
    );

    fixture.set_command_output(Some("https://example.test/abc\n".into()));
    let r = run(&mut s, "snap.upload", json!({}));
    assert_eq!(r["output"], "https://example.test/abc");
    assert_eq!(r["copied"], true);
    assert_eq!(
        fixture.clipboard(),
        Some(ClipboardData::Text("https://example.test/abc".into()))
    );
    let commands = fixture.commands();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].0, "up --public");
    assert_eq!(json!(commands[0].1.to_string_lossy()), r["path"]);
    assert_eq!(
        decode(&commands[0].1),
        export_px,
        "the command gets the render"
    );

    // A command that fails or times out (both `io` from the launcher) changes nothing.
    fixture.set_clipboard(None);
    for code in [ErrorCode::Io, ErrorCode::Unsupported] {
        fixture.fail_next(Service::Launcher, code);
        assert_eq!(fails(&mut s, "snap.upload", json!({})), code);
        assert_eq!(fixture.clipboard(), None);
    }
    // Empty output uploads but copies nothing.
    fixture.set_command_output(Some("  \n".into()));
    let r = run(&mut s, "snap.upload", json!({}));
    assert_eq!(r["copied"], false);
    assert_eq!(fixture.clipboard(), None);
    // A clipboard failure after the upload is reported, not fatal.
    fixture.set_command_output(Some("url".into()));
    fixture.fail_next(Service::Clipboard, ErrorCode::Io);
    let r = run(&mut s, "snap.upload", json!({}));
    assert_eq!(r["copied"], false);
    assert!(r["copy_error"].is_string());
}

#[test]
fn open_with_hands_the_render_to_the_desktop() {
    let tmp = TempDir::new("m3.12-open-with").unwrap();
    let (mut s, fixture) = session();
    framed_doc(&mut s, tmp.path());
    let r = run(&mut s, "snap.open_with", json!({}));
    let opened = fixture.opened();
    assert_eq!(opened.len(), 1);
    assert_eq!(json!(opened[0].to_string_lossy()), r["path"]);
    assert_eq!(opened[0].file_name().unwrap(), "shot.png");
    assert!(decode(&opened[0]).width() > 6);
    fixture.fail_next(Service::Launcher, ErrorCode::Cancelled);
    assert_eq!(
        fails(&mut s, "snap.open_with", json!({})),
        ErrorCode::Cancelled
    );
}
