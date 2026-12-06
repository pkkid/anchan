//! `Session::sync_ruler_blur` on a fixture platform: the `ruler.blur` setting turns the
//! platform's blur request on and off, the region follows a resize, a window that stops showing
//! the ruler has its blur dropped, a move holds it off until the ruler lands, and a compositor
//! that cannot blur is asked once.
#![cfg(test)]

use anchan_engine::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use anchan_engine::ruler::RulerShape;
use anchan_engine::{Fixture, Platform, RegionRect, Session};
use serde_json::json;

/// The window the requests go to. The fixture never reads its handles.
struct Root;

impl HasWindowHandle for Root {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for Root {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

fn session(fx: &Fixture) -> Session {
    Session::new().unwrap().with_platform(Platform::fixture(fx))
}

fn ruler(width: u32, height: u32) -> Option<RulerShape> {
    Some(RulerShape {
        width,
        height,
        radius: 0,
    })
}

fn whole(width: i32, height: i32) -> Option<Vec<RegionRect>> {
    Some(vec![RegionRect {
        x: 0,
        y: 0,
        width,
        height,
    }])
}

#[test]
fn the_setting_turns_the_request_on_and_off() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let mut s = session(&fx);
    // The first sync probes the compositor with no blur.
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests(), vec![None]);
    // The same again asks nothing.
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests().len(), 1);

    s.execute("ruler.blur.set", json!({ "on": true })).unwrap();
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests()[1], whole(600, 40));
    assert!(s.ruler_blur().on());
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests().len(), 2, "no repeat");

    s.execute("ruler.blur.set", json!({ "on": false })).unwrap();
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests()[2], None);
    assert!(!s.ruler_blur().on());
}

#[test]
fn the_region_follows_a_resize_and_the_ruler_shape() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let mut s = session(&fx);
    s.execute("ruler.blur.set", json!({ "on": true })).unwrap();
    s.sync_ruler_blur(&Root, ruler(600, 40));
    s.sync_ruler_blur(&Root, ruler(40, 600));
    assert_eq!(fx.blur_requests(), vec![whole(600, 40), whole(40, 600)]);
    // Rounded corners cut the region into rows.
    let rounded = Some(RulerShape {
        width: 40,
        height: 600,
        radius: 4,
    });
    s.sync_ruler_blur(&Root, rounded);
    assert_eq!(fx.blur_requests()[2].as_ref().unwrap().len(), 9);
}

#[test]
fn a_window_that_stops_showing_the_ruler_loses_its_blur() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let mut s = session(&fx);
    s.execute("ruler.blur.set", json!({ "on": true })).unwrap();
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert!(s.ruler_blur().hosted());
    // The root window now shows the main window: drop the blur.
    s.sync_ruler_blur(&Root, None);
    assert_eq!(fx.blur_requests().last().cloned(), Some(None));
    assert!(!s.ruler_blur().hosted());
    s.sync_ruler_blur(&Root, None);
    assert_eq!(fx.blur_requests().len(), 2, "no repeat");
}

#[test]
fn a_compositor_without_blur_is_asked_once() {
    let fx = Fixture::new();
    let mut s = session(&fx);
    s.execute("ruler.blur.set", json!({ "on": true })).unwrap();
    assert!(!s.ruler_blur().unavailable());
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert!(s.ruler_blur().unavailable());
    // Resizes and toggles ask nothing more.
    s.sync_ruler_blur(&Root, ruler(800, 40));
    s.execute("ruler.blur.set", json!({ "on": false })).unwrap();
    s.sync_ruler_blur(&Root, ruler(800, 40));
    assert_eq!(fx.blur_requests().len(), 1);
    // The setting itself still saves.
    let on = s.execute("ruler.blur.set", json!({})).unwrap();
    assert_eq!(on["ruler"]["blur"], true);
}

#[test]
fn a_held_blur_is_dropped_while_the_ruler_moves_and_comes_back_after() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let mut s = session(&fx);
    s.execute("ruler.blur.set", json!({ "on": true })).unwrap();
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests().last().cloned(), Some(whole(600, 40)));
    // The compositor takes the window to move it: the blur goes, once.
    s.hold_ruler_blur(true);
    assert!(s.ruler_blur().held());
    s.sync_ruler_blur(&Root, ruler(600, 40));
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests().last().cloned(), Some(None));
    assert_eq!(fx.blur_requests().len(), 2);
    assert!(
        s.ruler_blur().hosted(),
        "the ruler still shows in the window"
    );
    assert_eq!(
        s.settings().get("ruler.blur").unwrap(),
        true,
        "the setting stays"
    );
    // It lands: the same region comes back.
    s.hold_ruler_blur(false);
    s.sync_ruler_blur(&Root, ruler(600, 40));
    assert_eq!(fx.blur_requests().last().cloned(), Some(whole(600, 40)));
    assert_eq!(fx.blur_requests().len(), 3);
}
