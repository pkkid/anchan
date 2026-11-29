//! Integration tests for shade-fs, one module per area.

#[path = "fs/atomic.rs"]
mod atomic;
#[path = "fs/backups.rs"]
mod backups;
#[path = "fs/trash.rs"]
mod trash;
