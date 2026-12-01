//! Snap's own area selector through `Session::execute`: `snap.capture` with a window freezes
//! the desktop, `snap.select.commit` crops it into a document and `snap.select.cancel` drops
//! it (docs/commands.md, snap, Selection).
#![cfg(test)]

use serde_json::{Value, json};
use shade_core::{ErrorCode, PixelRect};
use shade_engine::{History, Session, Tool, WindowRequest};
use shade_platform::{ClipboardData, Fixture, Monitor, Platform, RgbaImage, Service};

/// An 8 x 2 desktop of two 4 x 2 monitors, every pixel distinct.
fn desktop() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..2u8 {
        for x in 0..8u8 {
            px.extend_from_slice(&[x * 30, y * 100, 50, 255]);
        }
    }
    RgbaImage::new(8, 2, px).unwrap()
}

fn monitor(name: &str, x: i32) -> Monitor {
    Monitor {
        name: name.into(),
        x,
        y: 0,
        width: 2,
        height: 1,
        scale: 2.0,
    }
}

fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

/// A session with a window on a fixture desktop of two monitors at 2x.
fn session() -> (Session, Fixture) {
    let fx = Fixture::with_screen(desktop());
    fx.set_monitors(vec![monitor("DP-1", 0), monitor("DP-2", 2)]);
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    s.set_has_window(true);
    (s, fx)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

#[test]
fn an_area_capture_with_a_window_freezes_the_desktop_and_waits() {
    let (mut s, fx) = session();
    // The platform's own area picker is never asked: its scripted area would fail.
    fx.set_area(Some(rect(50, 50, 1, 1)));
    let out = run(&mut s, "snap.capture", json!({"mode": "area"}));
    assert_eq!(out["selecting"], true);
    assert_eq!(out["mode"], "area");
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(8), json!(2))
    );
    assert_eq!(out["scale"], 2.0, "from the layout");
    assert_eq!(out["monitors"][1]["name"], "DP-2");
    assert_eq!(out["monitors"][1]["rect"], json!(rect(4, 0, 4, 2)));
    let sel = s.selection().unwrap();
    assert_eq!(sel.image(), &desktop());
    assert_eq!(sel.monitors().len(), 2);
    assert!(s.snap().document().is_none(), "no document until a commit");
    assert_eq!(s.undo().undo_len(History::Doc), 0);
    assert!(s.take_window_requests().is_empty());
}

#[test]
fn commit_crops_into_one_undoable_capture_and_closes_the_selector() {
    let (mut s, fx) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(s.selection().unwrap().mode().as_str(), "screen");
    // The UI commits the rectangle of the monitor its window is on.
    let out = run(
        &mut s,
        "snap.select.commit",
        json!({"rect": rect(4, 0, 4, 2)}),
    );
    assert_eq!(out["selecting"], false);
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(4), json!(2))
    );
    assert_eq!(out["scale"], 2.0);
    assert_eq!(out["after"], json!({"copied": true, "opened": true}));
    let want = desktop().crop(rect(4, 0, 4, 2)).unwrap();
    assert_eq!(s.snap().document().unwrap().source().image(), &want);
    assert_eq!(fx.clipboard(), Some(ClipboardData::Image(want)));
    assert!(s.selection().is_none());
    assert_eq!(
        s.take_window_requests(),
        [WindowRequest::OpenTool { tool: Tool::Snap }]
    );
    assert_eq!(s.undo().undo_len(History::Doc), 1);
    run(&mut s, "snap.undo", json!({}));
    assert!(s.snap().document().is_none());
}

#[test]
fn a_rectangle_outside_the_screen_is_refused_and_keeps_the_selector() {
    let (mut s, _) = session();
    run(&mut s, "snap.capture", json!({"mode": "area"}));
    for bad in [rect(6, 0, 3, 1), rect(-1, 0, 2, 2), rect(0, 0, 0, 2)] {
        assert_eq!(
            fails(&mut s, "snap.select.commit", json!({ "rect": bad })),
            ErrorCode::BadParams,
            "{bad:?}"
        );
    }
    assert!(s.selection().is_some());
    assert!(s.snap().document().is_none());
}

#[test]
fn cancel_drops_the_selection_and_changes_nothing() {
    let (mut s, fx) = session();
    fx.set_clipboard(Some(ClipboardData::Text("keep".into())));
    run(&mut s, "snap.capture", json!({"mode": "area"}));
    assert_eq!(
        run(&mut s, "snap.select.cancel", json!({})),
        json!({"selecting": false})
    );
    assert!(s.selection().is_none());
    assert!(s.snap().document().is_none());
    assert_eq!(fx.clipboard(), Some(ClipboardData::Text("keep".into())));
    for id in ["snap.select.cancel", "snap.select.commit"] {
        let params = if id.ends_with("commit") {
            json!({"rect": rect(0, 0, 1, 1)})
        } else {
            json!({})
        };
        assert_eq!(fails(&mut s, id, params), ErrorCode::Disabled, "{id}");
    }
}

#[test]
fn without_a_window_the_platform_picks_and_screen_is_the_whole_desktop() {
    let (mut s, fx) = session();
    s.set_has_window(false);
    fx.set_area(Some(rect(1, 0, 2, 2)));
    let out = run(&mut s, "snap.capture", json!({"mode": "area"}));
    assert_eq!(out["width"], 2);
    let out = run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(out["width"], 8, "no window, so no current monitor");
    assert!(s.selection().is_none());
}

#[test]
fn a_failed_or_unknown_layout_still_freezes_the_screen() {
    let (mut s, fx) = session();
    fx.fail_next(Service::Monitors, ErrorCode::Unsupported);
    let out = run(&mut s, "snap.capture", json!({"mode": "area"}));
    assert_eq!(out["monitors"], json!([]));
    assert_eq!(out["scale"], 1.0, "the screenshot's own scale");
    // A failed capture opens nothing.
    run(&mut s, "snap.select.cancel", json!({}));
    fx.fail_next(Service::Screen, ErrorCode::Cancelled);
    assert_eq!(
        fails(&mut s, "snap.capture", json!({"mode": "screen"})),
        ErrorCode::Cancelled
    );
    assert!(s.selection().is_none());
}
