//! Rolling backups: keep the newest N copies of a file.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anchan_core::{Clock, Error, ErrorCode, Result};

use crate::atomic::{self, create_dir_all};
use crate::hash::Version;
use crate::io_error;

/// Digits in a backup's timestamp (Unix milliseconds, zero padded so names sort by age).
const STAMP_DIGITS: usize = 20;

/// Keeps up to `keep` copies of each file in one directory, newest first.
///
/// A copy of `blue.json` is named `blue.json.<unix-ms>.bak`. Taking a backup is a normal
/// atomic write; the oldest copies beyond `keep` are then removed. They are Anchan's own extra
/// copies, so removing them does not go through the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backups {
    dir: PathBuf,
    keep: usize,
}

impl Backups {
    /// Backups in `dir`, keeping `keep` copies per file (at least one).
    pub fn new(dir: impl Into<PathBuf>, keep: usize) -> Self {
        Backups {
            dir: dir.into(),
            keep: keep.max(1),
        }
    }

    /// How many copies per file are kept.
    pub fn keep(&self) -> usize {
        self.keep
    }

    /// Copy `source` into the backups, then drop the oldest copies beyond the limit.
    ///
    /// Returns the new copy, or `None` when there was nothing to do: `source` does not exist,
    /// or the newest copy already holds the same bytes.
    pub fn backup(&self, source: &Path, clock: &dyn Clock) -> Result<Option<PathBuf>> {
        let name = file_name(source)?;
        let contents = match atomic::read(source) {
            Ok(c) => c,
            Err(err) if err.code == ErrorCode::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        create_dir_all(&self.dir)?;
        let existing = self.list(source)?;
        if let Some(newest) = existing.first()
            && atomic::version(newest)? == contents.version
        {
            return Ok(None);
        }

        let mut stamp = clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        // Never sort before an existing copy, even if the clock went backwards.
        if let Some(latest) = existing.first().and_then(|p| stamp_of(p, &name)) {
            stamp = stamp.max(latest.saturating_add(1));
        }
        let mut written = None;
        for _ in 0..1000 {
            let path = self.dir.join(format!("{name}.{stamp:0STAMP_DIGITS$}.bak"));
            match atomic::write(&path, &contents.bytes, &Version::Absent) {
                Ok(_) => {
                    written = Some(path);
                    break;
                }
                // Taken by a copy made in the same millisecond: try the next one.
                Err(_) if path.exists() => stamp = stamp.saturating_add(1),
                Err(err) => return Err(err),
            }
        }
        let Some(path) = written else {
            return Err(Error::new(ErrorCode::Io, "no free backup name"));
        };

        // The new copy is safe; failing to prune only leaves an extra old copy, which the next
        // backup tries again, so it is not reported as a failed backup.
        if let Ok(all) = self.list(source) {
            for old in all.iter().skip(self.keep) {
                let _ = fs::remove_file(old);
            }
        }
        Ok(Some(path))
    }

    /// The copies of `source`, newest first.
    pub fn list(&self, source: &Path) -> Result<Vec<PathBuf>> {
        let name = file_name(source)?;
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_error("cannot list", &self.dir, &e)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| io_error("cannot list", &self.dir, &e))?;
            let path = entry.path();
            if let Some(stamp) = stamp_of(&path, &name) {
                found.push((stamp, path));
            }
        }
        found.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        Ok(found.into_iter().map(|(_, p)| p).collect())
    }
}

fn file_name(source: &Path) -> Result<String> {
    source
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or_else(|| Error::bad_params(format!("cannot back up {}", source.display())))
}

/// The timestamp in a backup of `name`, or `None` if `path` is not one.
fn stamp_of(path: &Path, name: &str) -> Option<u64> {
    let file = path.file_name()?.to_str()?;
    let digits = file
        .strip_prefix(name)?
        .strip_prefix('.')?
        .strip_suffix(".bak")?;
    if digits.len() != STAMP_DIGITS || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_backup_names_match() {
        let stamp = "00000000000000000042";
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(
            stamp_of(&p(&format!("a.json.{stamp}.bak")), "a.json"),
            Some(42)
        );
        assert_eq!(
            stamp_of(&p(&format!("ab.json.{stamp}.bak")), "a.json"),
            None
        );
        assert_eq!(stamp_of(&p("a.json.42.bak"), "a.json"), None);
        assert_eq!(stamp_of(&p(&format!("a.json.{stamp}.tmp")), "a.json"), None);
    }
}
