//! Helpers shared by the unit tests of the gate and its checks: a quiet [`Ctx`] and scratch
//! folders that clean up after themselves.

use std::fs;
use std::path::PathBuf;

use crate::ci::Ctx;

/// A context for `root` that prints nothing.
pub fn quiet(root: PathBuf) -> Ctx {
    Ctx {
        quiet: true,
        ..Ctx::new(root)
    }
}

/// A fresh folder under the temp dir, removed when dropped.
pub struct Scratch {
    pub root: PathBuf,
}

impl Scratch {
    /// Makes `anchan-xtask-<name>-<pid>`, replacing any leftover from an earlier run.
    pub fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("anchan-xtask-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Scratch { root }
    }

    /// Writes `text` to `rel` below the root, making folders as needed.
    pub fn write(&self, rel: &str, text: &str) -> &Scratch {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
        self
    }

    /// A quiet context for this folder.
    pub fn ctx(&self) -> Ctx {
        quiet(self.root.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
