//! Integration tests for anchan-fs, one module per area.

#[path = "fs/atomic.rs"]
mod atomic;
#[path = "fs/backups.rs"]
mod backups;
#[path = "fs/dirs.rs"]
mod dirs;
#[path = "fs/trash.rs"]
mod trash;
