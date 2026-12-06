//! The Pictures dir and the names of new screenshots.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use anchan_fs::{AppDirs, SCREENSHOTS_FOLDER, screenshot_file_name};

#[test]
fn screenshots_live_in_the_pictures_dir() {
    let dirs = AppDirs::new("/d", "/c");
    assert_eq!(dirs.pictures_dir(), None);
    assert_eq!(dirs.screenshots_dir(), None);
    let dirs = dirs.with_pictures_dir("/home/u/Pictures");
    assert_eq!(dirs.pictures_dir(), Some(Path::new("/home/u/Pictures")));
    assert_eq!(
        dirs.screenshots_dir(),
        Some(Path::new("/home/u/Pictures").join(SCREENSHOTS_FOLDER))
    );
}

#[test]
fn screenshot_names_are_dated_in_utc() {
    // 2026-11-29 14:03:22 UTC.
    let t = UNIX_EPOCH + Duration::from_secs(1_795_961_002);
    assert_eq!(
        screenshot_file_name(t, "png"),
        "Screenshot 2026-11-29 14-03-22.png"
    );
    assert_eq!(
        screenshot_file_name(UNIX_EPOCH, "jpg"),
        "Screenshot 1970-01-01 00-00-00.jpg"
    );
}
