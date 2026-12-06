//! Rolling backups.

use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use anchan_core::ManualClock;
use anchan_fs::testing::TempDir;
use anchan_fs::{Backups, Version, read, write};

#[test]
fn backups_rotate_keeping_the_newest() {
    let tmp = TempDir::new("fs-rotate").unwrap();
    let source = tmp.path().join("blue.json");
    let backups = Backups::new(tmp.path().join("backups"), 3);
    let clock = ManualClock::new(UNIX_EPOCH + Duration::from_secs(1_700_000_000));

    let mut version = Version::Absent;
    for i in 0..5 {
        version = write(&source, format!("v{i}").as_bytes(), &version).unwrap();
        assert!(backups.backup(&source, &clock).unwrap().is_some());
        clock.advance(Duration::from_secs(1));
    }

    let kept = backups.list(&source).unwrap();
    let contents: Vec<Vec<u8>> = kept.iter().map(|p| read(p).unwrap().bytes).collect();
    assert_eq!(contents, [b"v4".to_vec(), b"v3".to_vec(), b"v2".to_vec()]);
    assert_eq!(fs::read_dir(tmp.path().join("backups")).unwrap().count(), 3);
}

#[test]
fn unchanged_or_missing_files_make_no_backup() {
    let tmp = TempDir::new("fs-unchanged").unwrap();
    let source = tmp.path().join("blue.json");
    let backups = Backups::new(tmp.path().join("backups"), 2);
    let clock = ManualClock::new(UNIX_EPOCH);

    assert_eq!(backups.backup(&source, &clock).unwrap(), None);
    write(&source, b"same", &Version::Absent).unwrap();
    assert!(backups.backup(&source, &clock).unwrap().is_some());
    clock.advance(Duration::from_secs(5));
    assert_eq!(backups.backup(&source, &clock).unwrap(), None);
    assert_eq!(backups.list(&source).unwrap().len(), 1);
}

#[test]
fn copies_in_the_same_millisecond_or_after_a_clock_jump_back_keep_their_order() {
    let tmp = TempDir::new("fs-sametime").unwrap();
    let source = tmp.path().join("blue.json");
    let other = tmp.path().join("red.json");
    let backups = Backups::new(tmp.path().join("backups"), 10);
    let clock = ManualClock::new(UNIX_EPOCH + Duration::from_secs(100));

    let mut version = Version::Absent;
    for (i, back) in [0u64, 0, 50].into_iter().enumerate() {
        clock.set(UNIX_EPOCH + Duration::from_secs(100 - back));
        version = write(&source, format!("v{i}").as_bytes(), &version).unwrap();
        backups.backup(&source, &clock).unwrap();
    }
    write(&other, b"red", &Version::Absent).unwrap();
    backups.backup(&other, &clock).unwrap();

    let newest_first: Vec<Vec<u8>> = backups
        .list(&source)
        .unwrap()
        .iter()
        .map(|p| read(p).unwrap().bytes)
        .collect();
    assert_eq!(
        newest_first,
        [b"v2".to_vec(), b"v1".to_vec(), b"v0".to_vec()]
    );
    assert_eq!(backups.list(&other).unwrap().len(), 1);
}

#[test]
fn keep_is_at_least_one() {
    assert_eq!(Backups::new("x", 0).keep(), 1);
}
