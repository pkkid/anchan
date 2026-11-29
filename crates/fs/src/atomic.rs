//! Versioned reads and atomic, compare-before-replace writes.
//!
//! A write goes: create a temp file next to the target, write and fsync it, check the target
//! still holds the version the caller read, rename the temp file over the target, then fsync
//! the directory so the rename itself is durable. A crash at any point leaves either the old
//! file or the new one, never a mix. A stray temp file (`.<name>.<pid>.<n>.shade-tmp`) is the
//! worst that can be left behind.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use shade_core::{Error, ErrorCode, Result};

use crate::hash::{ContentHash, Version};
use crate::io_error;

/// The largest file [`read`] loads: 256 MiB. Use [`read_limited`] to pick another cap.
pub const DEFAULT_READ_LIMIT: u64 = 256 * 1024 * 1024;

/// A file's bytes and the version they are, for passing back to [`write`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    /// Everything the file held.
    pub bytes: Vec<u8>,
    /// The version to hand to [`write`] when saving over this file.
    pub version: Version,
}

/// Read a whole file of at most [`DEFAULT_READ_LIMIT`] bytes.
///
/// A missing file is a `not_found` error; use [`version`] to tell "absent" from "present".
pub fn read(path: &Path) -> Result<Contents> {
    read_limited(path, DEFAULT_READ_LIMIT)
}

/// Read a whole file, failing with `bad_params` if it holds more than `limit` bytes.
pub fn read_limited(path: &Path, limit: u64) -> Result<Contents> {
    let file = File::open(path).map_err(|e| io_error("cannot open", path, &e))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| io_error("cannot read", path, &e))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(Error::bad_params(format!(
            "{} is larger than {limit} bytes",
            path.display()
        )));
    }
    let version = Version::of(&bytes);
    Ok(Contents { bytes, version })
}

/// The current version of `path`: [`Version::Absent`] when there is no file.
///
/// The file is hashed as a stream, so this works for files of any size, including ones read
/// with a raised [`read_limited`] cap.
pub fn version(path: &Path) -> Result<Version> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Version::Absent),
        Err(e) => return Err(io_error("cannot open", path, &e)),
    };
    ContentHash::of_reader(file)
        .map(Version::Present)
        .map_err(|e| io_error("cannot read", path, &e))
}

/// Create a directory and its parents. Succeeds if it already exists.
pub fn create_dir_all(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| io_error("cannot create directory", path, &e))
}

/// Atomically replace `path` with `bytes`, but only if it still holds `expected`.
///
/// Pass the [`Version`] from the [`read`] the new content is based on, or
/// [`Version::Absent`] to create a file that must not exist yet. If the file changed on disk
/// since then, nothing is written and the error is `io` with a message starting
/// "changed on disk". The parent directory must exist. A symlink is followed and its target
/// replaced. On Unix the old file's permissions carry over.
///
/// Returns the version now on disk.
pub fn write(path: &Path, bytes: &[u8], expected: &Version) -> Result<Version> {
    write_with(path, bytes, expected, false)
}

/// Like [`write`], for secrets: on Unix the file is created readable and writable by its
/// owner only (mode 0600), and the bytes are never on disk under a wider mode, even if an
/// older file had one. Elsewhere this is [`write`].
pub fn write_private(path: &Path, bytes: &[u8], expected: &Version) -> Result<Version> {
    write_with(path, bytes, expected, true)
}

fn write_with(path: &Path, bytes: &[u8], expected: &Version, private: bool) -> Result<Version> {
    let target = resolve_symlink(path)?;
    let dir = parent_dir(&target);
    let name = target
        .file_name()
        .ok_or_else(|| Error::bad_params(format!("{} is not a file path", path.display())))?;

    let mut temp = TempFile::create(&dir, name, private)?;
    temp.fill(bytes, &target, private)?;
    faults::check(faults::Step::BeforeCompare).map_err(|e| temp.fail(e))?;

    // Dropping `temp` on any early return removes it.
    let current = version(&target)?;
    if &current != expected {
        return Err(Error::new(
            ErrorCode::Io,
            format!(
                "changed on disk since it was read, not overwriting {}",
                target.display()
            ),
        ));
    }

    faults::check(faults::Step::BeforeRename).map_err(|e| temp.fail(e))?;
    temp.persist(&target)?;
    faults::check(faults::Step::BeforeDirSync).map_err(|e| io_error("cannot sync", &dir, &e))?;
    sync_dir(&dir);
    Ok(Version::of(bytes))
}

/// The real file a write to `path` should replace.
fn resolve_symlink(path: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::canonicalize(path).map_err(|e| io_error("cannot resolve symlink", path, &e))
        }
        _ => Ok(path.to_path_buf()),
    }
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Make the directory entry durable. Best effort: by now the rename has happened and the
/// file holds the new content, so a failure here is not reported as a failed write.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
    // Windows has no portable way to fsync a directory from std; NTFS journals the rename.
    #[cfg(not(unix))]
    let _ = dir;
}

/// A temp file next to the target that is removed unless it is renamed into place.
struct TempFile {
    path: PathBuf,
    file: Option<File>,
    armed: bool,
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl TempFile {
    /// A `private` temp file is created with mode 0600 on Unix.
    fn create(dir: &Path, name: &std::ffi::OsStr, private: bool) -> Result<TempFile> {
        let pid = std::process::id();
        let mut last_err = None;
        for _ in 0..64 {
            let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut temp_name = std::ffi::OsString::from(".");
            temp_name.push(name);
            temp_name.push(format!(".{pid}.{n}.shade-tmp"));
            let path = dir.join(temp_name);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            if private {
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            }
            #[cfg(not(unix))]
            let _ = private;
            match options.open(&path) {
                Ok(file) => {
                    return Ok(TempFile {
                        path,
                        file: Some(file),
                        armed: true,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last_err = Some(e),
                Err(e) => return Err(io_error("cannot create temp file in", dir, &e)),
            }
        }
        let err = last_err.unwrap_or_else(|| io::Error::other("no free temp name"));
        Err(io_error("cannot create temp file in", dir, &err))
    }

    /// Write and fsync the bytes, copying the target's permissions if it exists (a `private`
    /// file keeps its 0600 instead).
    fn fill(&mut self, bytes: &[u8], target: &Path, private: bool) -> Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Err(Error::internal("temp file already closed"));
        };
        let half = bytes.len() / 2;
        let result = (|| {
            file.write_all(bytes.get(..half).unwrap_or_default())?;
            faults::check(faults::Step::MidWrite)?;
            file.write_all(bytes.get(half..).unwrap_or_default())?;
            // Unix modes carry over. On Windows the only permission is the read-only flag,
            // which would make the temp file impossible to clean up, so it is left alone.
            #[cfg(unix)]
            if !private && let Ok(meta) = fs::metadata(target) {
                file.set_permissions(meta.permissions())?;
            }
            #[cfg(not(unix))]
            let _ = target;
            faults::check(faults::Step::BeforeFileSync)?;
            file.sync_all()
        })();
        result.map_err(|e| self.fail(e))
    }

    /// Rename into place; on success there is nothing left to clean up.
    fn persist(mut self, target: &Path) -> Result<()> {
        drop(self.file.take());
        match fs::rename(&self.path, target) {
            Ok(()) => {
                self.armed = false;
                Ok(())
            }
            Err(e) => Err(io_error("cannot replace", target, &e)),
        }
    }

    /// Clean up after an I/O failure and turn it into the shared error.
    fn fail(&mut self, err: io::Error) -> Error {
        let error = io_error("cannot write", &self.path, &err);
        if faults::is_crash(&err) {
            // A simulated crash: the process "died", so nothing gets to clean up.
            self.armed = false;
        }
        error
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        drop(self.file.take());
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Fault injection for tests: make a write fail, or "crash", at a chosen step.
///
/// This only exists in this crate's own test build; release code has no way to arm it.
mod faults {
    use std::io;

    /// Points in [`super::write`] where a fault can be injected.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) enum Step {
        /// Half the bytes are in the temp file.
        MidWrite,
        /// All bytes are written but not fsynced.
        BeforeFileSync,
        /// The temp file is durable; the target has not been checked yet.
        BeforeCompare,
        /// The target matched; the rename has not happened.
        BeforeRename,
        /// The rename happened; the directory is not synced.
        BeforeDirSync,
    }

    #[cfg(test)]
    pub(crate) use armed::{Kind, arm};

    const CRASH: &str = "injected crash";

    pub(crate) fn check(step: Step) -> io::Result<()> {
        #[cfg(test)]
        {
            let hit = armed::FAULT.with(|f| match f.get() {
                Some((s, kind)) if s == step => {
                    f.set(None);
                    Some(kind)
                }
                _ => None,
            });
            match hit {
                Some(Kind::Error) => return Err(io::Error::other("injected fault")),
                Some(Kind::Crash) => return Err(io::Error::other(CRASH)),
                None => {}
            }
        }
        let _ = step;
        Ok(())
    }

    pub(crate) fn is_crash(err: &io::Error) -> bool {
        cfg!(test) && err.kind() == io::ErrorKind::Other && err.to_string() == CRASH
    }

    #[cfg(test)]
    mod armed {
        use std::cell::Cell;

        use super::Step;

        /// How an injected fault behaves.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Kind {
            /// An I/O error; the write cleans up after itself.
            Error,
            /// The process dies: no cleanup runs.
            Crash,
        }

        thread_local! {
            pub(super) static FAULT: Cell<Option<(Step, Kind)>> = const { Cell::new(None) };
        }

        /// Arm a fault for the next write on this thread. It fires once.
        pub(crate) fn arm(step: Step, kind: Kind) {
            FAULT.with(|f| f.set(Some((step, kind))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::faults::{Kind, Step, arm};
    use super::*;
    use crate::testing::TempDir;

    const STEPS: [Step; 5] = [
        Step::MidWrite,
        Step::BeforeFileSync,
        Step::BeforeCompare,
        Step::BeforeRename,
        Step::BeforeDirSync,
    ];

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_interrupted_write_keeps_the_old_content_and_cleans_up() {
        for step in STEPS {
            let tmp = TempDir::new("m1.2-fault").unwrap();
            let path = tmp.path().join("palette.json");
            let old = write(&path, b"old content", &Version::Absent).unwrap();

            arm(step, Kind::Error);
            let result = write(&path, b"new content that is longer", &old);
            let on_disk = fs::read(&path).unwrap();

            if step == Step::BeforeDirSync {
                // The rename already happened: the new content is in place.
                assert!(result.is_err(), "{step:?}");
                assert_eq!(on_disk, b"new content that is longer", "{step:?}");
            } else {
                let err = result.unwrap_err();
                assert_eq!(err.code, ErrorCode::Io, "{step:?}");
                assert_eq!(on_disk, b"old content", "{step:?}");
            }
            assert_eq!(entries(tmp.path()), ["palette.json"], "{step:?}");
        }
    }

    #[test]
    fn a_crash_mid_write_never_leaves_a_torn_file() {
        for step in STEPS {
            let tmp = TempDir::new("m1.2-crash").unwrap();
            let path = tmp.path().join("palette.json");
            let old = write(&path, b"old content", &Version::Absent).unwrap();

            arm(step, Kind::Crash);
            let _ = write(&path, b"new content", &old);

            let on_disk = fs::read(&path).unwrap();
            assert!(
                on_disk == b"old content" || on_disk == b"new content",
                "{step:?}: {on_disk:?}"
            );
            // The next run can carry on: read, then write over whatever is there.
            let now = read(&path).unwrap();
            write(&path, b"after restart", &now.version).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"after restart");
            // Only stray temp files can be left behind, never a half-written target.
            for name in entries(tmp.path()) {
                assert!(
                    name == "palette.json" || name.ends_with(".shade-tmp"),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_crash_before_the_rename_leaves_only_a_temp_file() {
        let tmp = TempDir::new("m1.2-crash-temp").unwrap();
        let path = tmp.path().join("a.txt");
        arm(Step::BeforeRename, Kind::Crash);
        assert!(write(&path, b"x", &Version::Absent).is_err());
        assert!(!path.exists());
        let names = entries(tmp.path());
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with(".a.txt.") && names[0].ends_with(".shade-tmp"));
    }

    #[cfg(unix)]
    #[test]
    fn a_private_write_is_owner_only_even_over_a_wider_file() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let tmp = TempDir::new("fs-private").unwrap();
        let path = tmp.path().join("token");
        let v = write_private(&path, b"secret", &Version::Absent).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"secret");

        // An older file readable by everyone does not pass its mode on.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"second", &v).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(entries(tmp.path()), ["token"]);
    }

    #[test]
    fn a_private_write_still_refuses_a_changed_file() {
        let tmp = TempDir::new("fs-private-changed").unwrap();
        let path = tmp.path().join("token");
        write_private(&path, b"a", &Version::Absent).unwrap();
        let err = write_private(&path, b"b", &Version::Absent).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert_eq!(fs::read(&path).unwrap(), b"a");
    }

    #[test]
    fn faults_fire_once() {
        let tmp = TempDir::new("m1.2-fault-once").unwrap();
        let path = tmp.path().join("a.txt");
        arm(Step::BeforeRename, Kind::Error);
        assert!(write(&path, b"x", &Version::Absent).is_err());
        assert!(write(&path, b"x", &Version::Absent).is_ok());
    }
}
