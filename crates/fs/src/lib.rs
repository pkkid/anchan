//! The only crate that writes files: atomic writes, data and config dirs, trash.
//!
//! Every write Anchan makes goes through this crate, so data safety lives in one place
//! (docs/architecture.md §9):
//!
//! - [`write`] is atomic (temp file, fsync, rename, fsync the directory) and refuses to
//!   overwrite a file whose content changed since it was [`read`]. Callers pass the
//!   [`Version`] they read, or [`Version::Absent`] to create a new file.
//! - [`AppDirs`] finds the platform data and config dirs, and can be pointed anywhere for tests.
//! - [`Trash`] moves files to the OS trash instead of deleting them.
//! - [`Backups`] keeps the newest N copies of a file, for palettes.
//!
//! Failures come back as the shared [`anchan_core::Error`].
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod atomic;
mod backups;
mod dirs;
mod hash;
pub mod testing;
mod trash;
mod utc;

pub use atomic::{
    Contents, DEFAULT_READ_LIMIT, create_dir_all, read, read_limited, version, write, write_private,
};
pub use backups::Backups;
pub use dirs::{
    AppDirs, CONFIG_DIR_ENV, CONFIG_FILE, DATA_DIR_ENV, PICTURES_DIR_ENV, SCREENSHOTS_FOLDER,
    screenshot_file_name,
};
pub use hash::{ContentHash, Version};
pub use trash::Trash;

use std::io;
use std::path::Path;

use anchan_core::{Error, ErrorCode};

/// Turn an I/O error about `path` into the shared error, keeping the useful codes.
pub(crate) fn io_error(what: &str, path: &Path, err: &io::Error) -> Error {
    let code = match err.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
        io::ErrorKind::ReadOnlyFilesystem => ErrorCode::ReadOnly,
        _ => ErrorCode::Io,
    };
    Error::new(code, format!("{what} {}: {err}", path.display()))
}
