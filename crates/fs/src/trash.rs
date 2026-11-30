//! Deleting means moving to the trash, so a delete can always be taken back.
//!
//! On Linux this implements the freedesktop.org Trash spec directly: the file moves to
//! `files/` in a trash dir and a `.trashinfo` next to it in `info/` records where it came from,
//! so the desktop's "Restore" puts it back. Files on other volumes go to that volume's
//! `$topdir/.Trash/$uid` or `$topdir/.Trash-$uid`. On macOS files move into `~/.Trash`.
//! Windows has no Recycle Bin support yet and reports `unsupported`.
//!
//! A file is only ever renamed, never copied and deleted, so a trash that cannot take it in one
//! rename (for example across volumes) fails and leaves the file where it was.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use shade_core::{Clock, Error, ErrorCode, Result};

use crate::io_error;

/// Where deleted files go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trash {
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// A freedesktop.org trash dir (`files/` plus `info/`).
    Freedesktop {
        home: PathBuf,
        /// Use per-volume trash dirs for files on other volumes (Unix only).
        topdirs: bool,
    },
    /// A plain folder: files move in under a free name (macOS `~/.Trash`).
    Folder(PathBuf),
    /// No trash on this platform yet.
    Unsupported,
}

impl Trash {
    /// The user's trash on this platform.
    ///
    /// Linux uses `$XDG_DATA_HOME/Trash` (`~/.local/share/Trash`) plus per-volume trash dirs,
    /// macOS `~/.Trash`. On Windows every [`Trash::trash`] call fails with `unsupported`.
    pub fn for_user() -> Result<Self> {
        let abs = |key: &str| {
            std::env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let home = || {
            abs("HOME")
                .ok_or_else(|| Error::new(ErrorCode::Unsupported, "no home directory is set"))
        };
        let kind = if cfg!(windows) {
            Kind::Unsupported
        } else if cfg!(target_os = "macos") {
            Kind::Folder(home()?.join(".Trash"))
        } else {
            let data = match abs("XDG_DATA_HOME") {
                Some(p) => p,
                None => home()?.join(".local").join("share"),
            };
            Kind::Freedesktop {
                home: data.join("Trash"),
                topdirs: true,
            }
        };
        Ok(Trash { kind })
    }

    /// A freedesktop.org trash in `dir` and nowhere else. Files on another volume fail.
    ///
    /// Tests point this at a temp dir so they never touch the real trash.
    pub fn freedesktop(dir: impl Into<PathBuf>) -> Self {
        Trash {
            kind: Kind::Freedesktop {
                home: dir.into(),
                topdirs: false,
            },
        }
    }

    /// A plain folder trash, as macOS uses.
    pub fn folder(dir: impl Into<PathBuf>) -> Self {
        Trash {
            kind: Kind::Folder(dir.into()),
        }
    }

    /// Move `path` (a file, directory or symlink) to the trash and return where it went.
    ///
    /// `clock` stamps the deletion date. A missing `path` is `not_found`; a trash that cannot
    /// take the file in one rename is `unsupported` and leaves the file in place.
    pub fn trash(&self, path: &Path, clock: &dyn Clock) -> Result<PathBuf> {
        let absolute =
            std::path::absolute(path).map_err(|e| io_error("cannot resolve", path, &e))?;
        let bad = || Error::bad_params(format!("cannot trash {}", absolute.display()));
        let name = absolute.file_name().ok_or_else(bad)?.to_os_string();
        // Resolve symlinks and `..` in the parent (not the entry itself, which may be a
        // symlink to trash as is), so the mount point and the recorded path are the real ones.
        let parent = absolute.parent().ok_or_else(bad)?;
        let parent = fs::canonicalize(parent).map_err(|e| io_error("cannot trash", path, &e))?;
        let source = parent.join(&name);
        fs::symlink_metadata(&source).map_err(|e| io_error("cannot trash", &source, &e))?;
        match &self.kind {
            Kind::Unsupported => Err(Error::new(
                ErrorCode::Unsupported,
                "moving files to the Recycle Bin is not supported yet",
            )),
            Kind::Folder(dir) => {
                crate::create_dir_all(dir)?;
                move_to_folder(&source, &name, dir)
            }
            Kind::Freedesktop { home, topdirs } => {
                let (dir, info_path) = pick_trash_dir(&source, home, *topdirs)?;
                move_to_freedesktop(&source, &name, &dir, &info_path, clock)
            }
        }
    }
}

/// The trash dir for `source`, and the path to write in its `.trashinfo`.
fn pick_trash_dir(source: &Path, home: &Path, topdirs: bool) -> Result<(PathBuf, PathBuf)> {
    if let Some(parent) = home.parent() {
        crate::create_dir_all(parent)?;
    }
    for dir in [home.to_path_buf(), home.join("files"), home.join("info")] {
        private_dir(&dir).map_err(|e| io_error("cannot create", &dir, &e))?;
    }
    #[cfg(unix)]
    if topdirs {
        use std::os::unix::fs::MetadataExt;
        let meta = |p: &Path| fs::symlink_metadata(p).map_err(|e| io_error("cannot stat", p, &e));
        let home_meta = meta(home)?;
        let source_dev = meta(source)?.dev();
        if source_dev != home_meta.dev() {
            let top = topdir(source, source_dev);
            let dir = topdir_trash(&top, process_uid().unwrap_or(home_meta.uid()))?;
            let relative = source.strip_prefix(&top).unwrap_or(source).to_path_buf();
            return Ok((dir, relative));
        }
    }
    let _ = topdirs;
    Ok((home.to_path_buf(), source.to_path_buf()))
}

/// Create a directory only its owner can read (on Unix), if it is missing.
fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(dir) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
        other => other,
    }
}

/// The effective uid of this process, from `/proc` (Linux). `None` elsewhere.
#[cfg(unix)]
fn process_uid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    // Fields: real, effective, saved, filesystem.
    line.split_whitespace().nth(2)?.parse().ok()
}

/// The mount point holding `source`: the highest ancestor on the same device.
#[cfg(unix)]
fn topdir(source: &Path, dev: u64) -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let mut top = source.parent().unwrap_or(source).to_path_buf();
    while let Some(parent) = top.parent() {
        match fs::metadata(parent) {
            Ok(m) if m.dev() == dev => top = parent.to_path_buf(),
            _ => break,
        }
    }
    top
}

/// The per-volume trash for `uid` under `top`, created if needed.
///
/// `$top/.Trash/$uid` when `$top/.Trash` is a real directory with the sticky bit, otherwise
/// `$top/.Trash-$uid`, which must be a real directory owned by `uid`.
#[cfg(unix)]
fn topdir_trash(top: &Path, uid: u32) -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    let make = |dir: &Path| -> io::Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let m = fs::symlink_metadata(dir)?;
        if !m.is_dir() || m.uid() != uid {
            return Err(io::Error::other("not a trash directory we own"));
        }
        for sub in ["files", "info"] {
            match fs::DirBuilder::new().mode(0o700).create(dir.join(sub)) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        Ok(())
    };

    let shared = top.join(".Trash");
    if let Ok(m) = fs::symlink_metadata(&shared)
        && m.is_dir()
        && m.permissions().mode() & 0o1000 != 0
    {
        let dir = shared.join(uid.to_string());
        if make(&dir).is_ok() {
            return Ok(dir);
        }
    }
    let dir = top.join(format!(".Trash-{uid}"));
    make(&dir).map_err(|_| {
        Error::new(
            ErrorCode::Unsupported,
            format!("no usable trash on the volume at {}", top.display()),
        )
    })?;
    Ok(dir)
}

/// Reserve a name with a `.trashinfo`, then rename the file in beside it.
fn move_to_freedesktop(
    source: &Path,
    name: &OsStr,
    dir: &Path,
    original: &Path,
    clock: &dyn Clock,
) -> Result<PathBuf> {
    let info_dir = dir.join("info");
    let files_dir = dir.join("files");
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode_path(original),
        deletion_date(clock)
    );
    for n in 1..=10_000u32 {
        let candidate = numbered(name, n);
        let mut info_name = candidate.clone();
        info_name.push(".trashinfo");
        let info_path = info_dir.join(&info_name);
        let target = files_dir.join(&candidate);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        let mut info = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_error("cannot create", &info_path, &e)),
        };
        let written = info
            .write_all(body.as_bytes())
            .and_then(|()| info.sync_all());
        drop(info);
        if let Err(e) = written {
            let _ = fs::remove_file(&info_path);
            return Err(io_error("cannot write", &info_path, &e));
        }
        match move_no_clobber(source, &target) {
            Ok(true) => return Ok(target),
            // An orphan without a .trashinfo took the name: release ours and try the next.
            Ok(false) => {
                let _ = fs::remove_file(&info_path);
            }
            Err(e) => {
                let _ = fs::remove_file(&info_path);
                return Err(rename_error(source, &e));
            }
        }
    }
    Err(Error::new(ErrorCode::Io, "no free name in the trash"))
}

fn move_to_folder(source: &Path, name: &OsStr, dir: &Path) -> Result<PathBuf> {
    for n in 1..=10_000u32 {
        let target = dir.join(numbered(name, n));
        match move_no_clobber(source, &target) {
            Ok(true) => return Ok(target),
            Ok(false) => {}
            Err(e) => return Err(rename_error(source, &e)),
        }
    }
    Err(Error::new(ErrorCode::Io, "no free name in the trash"))
}

/// Move `source` to `target` without ever replacing something already at `target`.
///
/// Returns `Ok(false)` when `target` is taken. A regular file is hard-linked into place, which
/// fails if the name exists, and then unlinked from its old place; a crash in between leaves it
/// in both places, never in neither. Directories, symlinks and file systems without hard links
/// fall back to a check then a rename, which leaves a tiny window for another process to
/// create `target` first.
fn move_no_clobber(source: &Path, target: &Path) -> io::Result<bool> {
    if fs::symlink_metadata(source)?.is_file() {
        match fs::hard_link(source, target) {
            Ok(()) => {
                if let Err(e) = fs::remove_file(source) {
                    let _ = fs::remove_file(target);
                    return Err(e);
                }
                return Ok(true);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => return Err(e),
            Err(_) => {}
        }
    }
    if fs::symlink_metadata(target).is_ok() {
        return Ok(false);
    }
    fs::rename(source, target).map(|()| true)
}

fn rename_error(source: &Path, err: &io::Error) -> Error {
    if err.kind() == io::ErrorKind::CrossesDevices {
        Error::new(
            ErrorCode::Unsupported,
            format!("{} is on another volume than the trash", source.display()),
        )
    } else {
        io_error("cannot move to the trash", source, err)
    }
}

/// `name` for the first try, then `stem.2.ext`, `stem.3.ext` and so on.
fn numbered(name: &OsStr, n: u32) -> OsString {
    if n == 1 {
        return name.to_os_string();
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name);
    let mut out = stem.to_os_string();
    out.push(format!(".{n}"));
    // A leading-dot name like ".bashrc" has no extension, so it stays whole.
    if let Some(ext) = path.extension() {
        out.push(".");
        out.push(ext);
    }
    out
}

/// Percent-encode a path for a `.trashinfo` `Path=` line, keeping `/` and unreserved bytes.
fn encode_path(path: &Path) -> String {
    let mut bytes = Vec::new();
    for (i, part) in path.components().enumerate() {
        match part {
            Component::RootDir => bytes.push(b'/'),
            other => {
                if i > 0 && bytes.last() != Some(&b'/') {
                    bytes.push(b'/');
                }
                bytes.extend_from_slice(os_bytes(other.as_os_str()).as_slice());
            }
        }
    }
    let mut out = String::with_capacity(bytes.len());
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(unix)]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    s.to_string_lossy().into_owned().into_bytes()
}

/// `YYYY-MM-DDThh:mm:ss` for the clock's current time, in UTC.
///
/// The spec asks for local time. Reading the time zone needs either libc or a time zone crate
/// with native dependencies on Windows and macOS, so Shade writes UTC; desktops that show the
/// date show it shifted by the UTC offset, and nothing else depends on it.
fn deletion_date(clock: &dyn Clock) -> String {
    let secs = clock
        .now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use shade_core::ManualClock;

    use super::*;

    #[test]
    fn deletion_dates_are_iso_utc() {
        let clock = ManualClock::new(UNIX_EPOCH);
        assert_eq!(deletion_date(&clock), "1970-01-01T00:00:00");
        clock.set(UNIX_EPOCH + Duration::from_secs(951_782_400 + 3661));
        assert_eq!(deletion_date(&clock), "2000-02-29T01:01:01");
        clock.set(UNIX_EPOCH + Duration::from_secs(1_798_761_599));
        assert_eq!(deletion_date(&clock), "2026-12-31T23:59:59");
    }

    #[test]
    fn names_are_numbered_before_the_extension() {
        let n = |s: &str, i| numbered(OsStr::new(s), i).to_string_lossy().into_owned();
        assert_eq!(n("a.png", 1), "a.png");
        assert_eq!(n("a.png", 2), "a.2.png");
        assert_eq!(n("a", 3), "a.3");
        assert_eq!(n(".bashrc", 2), ".bashrc.2");
        assert_eq!(n("a.tar.gz", 2), "a.tar.2.gz");
    }

    #[cfg(unix)]
    #[test]
    fn paths_are_percent_encoded() {
        assert_eq!(
            encode_path(Path::new("/home/u/My File%.png")),
            "/home/u/My%20File%25.png"
        );
        assert_eq!(encode_path(Path::new("pics/é.png")), "pics/%C3%A9.png");
    }

    #[cfg(unix)]
    mod topdirs {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

        use super::*;
        use crate::testing::TempDir;

        fn uid(dir: &Path) -> u32 {
            fs::metadata(dir).unwrap().uid()
        }

        #[test]
        fn a_sticky_shared_trash_gets_a_per_user_dir() {
            let tmp = TempDir::new("m1.2-topdir-shared").unwrap();
            let shared = tmp.path().join(".Trash");
            fs::create_dir(&shared).unwrap();
            fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
            let me = uid(tmp.path());
            let dir = topdir_trash(tmp.path(), me).unwrap();
            assert_eq!(dir, shared.join(me.to_string()));
            assert!(dir.join("files").is_dir() && dir.join("info").is_dir());
            let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }

        #[test]
        fn a_shared_trash_without_the_sticky_bit_is_skipped() {
            let tmp = TempDir::new("m1.2-topdir-nosticky").unwrap();
            fs::create_dir(tmp.path().join(".Trash")).unwrap();
            let me = uid(tmp.path());
            let dir = topdir_trash(tmp.path(), me).unwrap();
            assert_eq!(dir, tmp.path().join(format!(".Trash-{me}")));
        }

        #[test]
        fn a_symlinked_trash_is_refused() {
            let tmp = TempDir::new("m1.2-topdir-symlink").unwrap();
            let elsewhere = tmp.path().join("elsewhere");
            fs::create_dir(&elsewhere).unwrap();
            let me = uid(tmp.path());
            symlink(&elsewhere, tmp.path().join(".Trash")).unwrap();
            symlink(&elsewhere, tmp.path().join(format!(".Trash-{me}"))).unwrap();
            let err = topdir_trash(tmp.path(), me).unwrap_err();
            assert_eq!(err.code, ErrorCode::Unsupported);
            assert!(fs::read_dir(&elsewhere).unwrap().next().is_none());
        }

        #[test]
        fn the_topdir_is_the_highest_ancestor_on_the_device() {
            let tmp = TempDir::new("m1.2-topdir-walk").unwrap();
            let file = tmp.path().join("a").join("b.txt");
            fs::create_dir(tmp.path().join("a")).unwrap();
            fs::write(&file, b"x").unwrap();
            let dev = fs::metadata(&file).unwrap().dev();
            let top = topdir(&file, dev);
            assert!(tmp.path().starts_with(&top), "{}", top.display());
        }
    }
}
