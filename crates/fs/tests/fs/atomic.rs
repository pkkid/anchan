//! Versioned reads and atomic, compare-before-replace writes.

use std::fs;

use anchan_core::ErrorCode;
use anchan_fs::testing::TempDir;
use anchan_fs::{Version, read, read_limited, version, write};

#[test]
fn write_then_read_round_trips() {
    let tmp = TempDir::new("fs-rt").unwrap();
    let path = tmp.path().join("a.json");
    assert_eq!(version(&path).unwrap(), Version::Absent);
    let v1 = write(&path, b"one", &Version::Absent).unwrap();
    let read1 = read(&path).unwrap();
    assert_eq!(read1.bytes, b"one");
    assert_eq!(read1.version, v1);
    let v2 = write(&path, b"two", &read1.version).unwrap();
    assert_eq!(version(&path).unwrap(), v2);
    assert_ne!(v1, v2);
}

#[test]
fn a_file_changed_on_disk_is_not_overwritten() {
    let tmp = TempDir::new("fs-changed").unwrap();
    let path = tmp.path().join("a.json");
    let seen = write(&path, b"mine", &Version::Absent).unwrap();
    fs::write(&path, b"someone else's edit").unwrap();

    let err = write(&path, b"stale save", &seen).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(
        err.message.starts_with("changed on disk"),
        "{}",
        err.message
    );
    assert_eq!(fs::read(&path).unwrap(), b"someone else's edit");
    assert_eq!(
        fs::read_dir(tmp.path()).unwrap().count(),
        1,
        "temp file left behind"
    );
}

#[test]
fn a_deleted_file_is_not_recreated_from_a_stale_version() {
    let tmp = TempDir::new("fs-deleted").unwrap();
    let path = tmp.path().join("a.json");
    let seen = write(&path, b"mine", &Version::Absent).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(write(&path, b"stale", &seen).is_err());
    assert!(!path.exists());
}

#[test]
fn creating_refuses_to_clobber_an_existing_file() {
    let tmp = TempDir::new("fs-create").unwrap();
    let path = tmp.path().join("a.json");
    fs::write(&path, b"already here").unwrap();
    assert!(write(&path, b"new", &Version::Absent).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"already here");
}

#[test]
fn errors_carry_useful_codes() {
    let tmp = TempDir::new("fs-codes").unwrap();
    let missing = tmp.path().join("missing");
    assert_eq!(read(&missing).unwrap_err().code, ErrorCode::NotFound);
    let no_dir = tmp.path().join("no").join("such").join("file");
    assert_eq!(
        write(&no_dir, b"x", &Version::Absent).unwrap_err().code,
        ErrorCode::NotFound
    );
    let big = tmp.path().join("big");
    write(&big, &[0u8; 100], &Version::Absent).unwrap();
    assert_eq!(
        read_limited(&big, 99).unwrap_err().code,
        ErrorCode::BadParams
    );
    assert_eq!(read_limited(&big, 100).unwrap().bytes.len(), 100);
}

#[cfg(unix)]
#[test]
fn permissions_survive_and_symlinks_are_followed() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let tmp = TempDir::new("fs-perms").unwrap();
    let real = tmp.path().join("real.json");
    let link = tmp.path().join("link.json");
    let v = write(&real, b"one", &Version::Absent).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&real, &link).unwrap();

    write(&link, b"two", &v).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&real).unwrap(), b"two");
    let mode = fs::metadata(&real).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
#[ignore = "heavy: hashes a 257 MiB file"]
fn files_above_the_read_limit_can_still_be_saved_over() {
    let tmp = TempDir::new("fs-big").unwrap();
    let path = tmp.path().join("big.bin");
    let file = fs::File::create(&path).unwrap();
    // Sparse, so it costs no disk space.
    file.set_len(anchan_fs::DEFAULT_READ_LIMIT + 1024 * 1024)
        .unwrap();
    drop(file);
    assert!(read(&path).is_err());
    let seen = version(&path).unwrap();
    write(&path, b"small now", &seen).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"small now");
}
