//! Moving files to a freedesktop.org or folder trash.

use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use anchan_core::{ErrorCode, ManualClock};
use anchan_fs::Trash;
use anchan_fs::testing::TempDir;

fn clock() -> ManualClock {
    ManualClock::new(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
}

#[test]
fn trashing_moves_the_file_and_records_where_it_came_from() {
    let tmp = TempDir::new("fs-trash").unwrap();
    let trash_dir = tmp.path().join("Trash");
    let source = tmp.path().join("shot 1.png");
    fs::write(&source, b"pixels").unwrap();

    let trash = Trash::freedesktop(&trash_dir);
    let moved = trash.trash(&source, &clock()).unwrap();

    assert!(!source.exists());
    assert_eq!(moved, trash_dir.join("files").join("shot 1.png"));
    assert_eq!(fs::read(&moved).unwrap(), b"pixels");
    let info = fs::read_to_string(trash_dir.join("info").join("shot 1.png.trashinfo")).unwrap();
    let mut lines = info.lines();
    assert_eq!(lines.next(), Some("[Trash Info]"));
    let path_line = lines.next().unwrap();
    assert!(
        path_line.starts_with("Path=") && path_line.ends_with("/shot%201.png"),
        "{path_line}"
    );
    assert_eq!(lines.next(), Some("DeletionDate=2023-11-14T22:13:20"));
}

#[test]
fn name_clashes_get_numbered() {
    let tmp = TempDir::new("fs-clash").unwrap();
    let trash_dir = tmp.path().join("Trash");
    let trash = Trash::freedesktop(&trash_dir);
    let source = tmp.path().join("a.png");
    for i in 0..3 {
        fs::write(&source, format!("{i}")).unwrap();
        trash.trash(&source, &clock()).unwrap();
    }
    let files = trash_dir.join("files");
    let info = trash_dir.join("info");
    for (name, body) in [("a.png", "0"), ("a.2.png", "1"), ("a.3.png", "2")] {
        assert_eq!(fs::read_to_string(files.join(name)).unwrap(), body);
        assert!(info.join(format!("{name}.trashinfo")).is_file(), "{name}");
    }
}

#[test]
fn directories_can_be_trashed() {
    let tmp = TempDir::new("fs-trash-dir").unwrap();
    let dir = tmp.path().join("shots");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("x"), b"x").unwrap();
    let moved = Trash::freedesktop(tmp.path().join("Trash"))
        .trash(&dir, &clock())
        .unwrap();
    assert!(!dir.exists());
    assert!(moved.join("x").is_file());
}

#[test]
fn a_folder_trash_takes_files_too() {
    let tmp = TempDir::new("fs-folder").unwrap();
    let trash = Trash::folder(tmp.path().join(".Trash"));
    let source = tmp.path().join("a.png");
    fs::write(&source, b"1").unwrap();
    let first = trash.trash(&source, &clock()).unwrap();
    fs::write(&source, b"2").unwrap();
    let second = trash.trash(&source, &clock()).unwrap();
    assert_eq!(first.file_name().unwrap(), "a.png");
    assert_eq!(second.file_name().unwrap(), "a.2.png");
    assert_eq!(fs::read(second).unwrap(), b"2");
}

#[test]
fn missing_files_are_not_found_and_nothing_is_written() {
    let tmp = TempDir::new("fs-trash-missing").unwrap();
    let trash_dir = tmp.path().join("Trash");
    let err = Trash::freedesktop(&trash_dir)
        .trash(&tmp.path().join("nope"), &clock())
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert!(!trash_dir.exists());
}

#[test]
fn the_user_trash_is_found_without_touching_it() {
    // Only resolves the location; nothing is moved or created.
    let _ = Trash::for_user();
}

#[test]
fn an_orphan_already_in_the_trash_is_never_replaced() {
    let tmp = TempDir::new("fs-orphan").unwrap();
    let trash_dir = tmp.path().join("Trash");
    fs::create_dir_all(trash_dir.join("files")).unwrap();
    fs::write(trash_dir.join("files").join("a.png"), b"orphan").unwrap();
    let source = tmp.path().join("a.png");
    fs::write(&source, b"new").unwrap();

    let moved = Trash::freedesktop(&trash_dir)
        .trash(&source, &clock())
        .unwrap();
    assert_eq!(moved.file_name().unwrap(), "a.2.png");
    assert_eq!(
        fs::read(trash_dir.join("files").join("a.png")).unwrap(),
        b"orphan"
    );
    assert_eq!(fs::read(moved).unwrap(), b"new");
}

#[cfg(unix)]
#[test]
fn the_recorded_path_and_trash_dirs_are_the_real_private_ones() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let tmp = TempDir::new("fs-symparent").unwrap();
    let real = tmp.path().join("real");
    fs::create_dir(&real).unwrap();
    symlink(&real, tmp.path().join("link")).unwrap();
    fs::write(real.join("a.png"), b"x").unwrap();
    let trash_dir = tmp.path().join("Trash");

    Trash::freedesktop(&trash_dir)
        .trash(&tmp.path().join("link").join("a.png"), &clock())
        .unwrap();
    let info = fs::read_to_string(trash_dir.join("info").join("a.png.trashinfo")).unwrap();
    assert!(info.contains("/real/a.png\n"), "{info}");
    for dir in [
        &trash_dir,
        &trash_dir.join("files"),
        &trash_dir.join("info"),
    ] {
        let mode = fs::metadata(dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", dir.display());
    }
}
