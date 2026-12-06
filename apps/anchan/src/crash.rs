//! The crash log: a panic is appended to `crash.log` in the data dir (on Linux
//! `~/.local/share/anchan/crash.log`) with its message, place and backtrace, after the usual
//! report on stderr. A crash in a launch from the desktop has no terminal to show it, so the
//! log is what is left to look at.

use std::backtrace::Backtrace;
use std::fs::OpenOptions;
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The log's file name in the data dir.
pub const FILE: &str = "crash.log";

/// Installs the hook. Without a data dir (no `HOME`) panics only reach stderr.
pub fn install() {
    let Ok(dirs) = anchan_fs::AppDirs::from_env() else {
        return;
    };
    let path = dirs.data_dir().join(FILE);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let _ = append(&path, info);
    }));
}

/// One entry: when, the Anchan version, the message and place, and the backtrace.
fn report(info: &PanicHookInfo<'_>) -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into());
    let place = info
        .location()
        .map_or_else(|| "unknown place".into(), ToString::to_string);
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("unnamed");
    format!(
        "--- crash at unix time {secs}, anchan {}\nthread '{thread}' panicked at {place}:\n{message}\n{}\n",
        env!("CARGO_PKG_VERSION"),
        Backtrace::force_capture()
    )
}

fn append(path: &Path, info: &PanicHookInfo<'_>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(report(info).as_bytes())?;
    eprintln!("anchan: crash report saved to {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_appended_to_the_log() {
        let dir = std::env::temp_dir().join(format!("anchan-crash-{}", std::process::id()));
        let path = dir.join(FILE);
        let _ = std::fs::remove_dir_all(&dir);
        let previous = std::panic::take_hook();
        let hook_path = path.clone();
        std::panic::set_hook(Box::new(move |info| {
            let _ = append(&hook_path, info);
        }));
        for _ in 0..2 {
            let _ = std::panic::catch_unwind(|| panic!("boom in a test"));
        }
        std::panic::set_hook(previous);
        let log = std::fs::read_to_string(&path).unwrap();
        assert_eq!(log.matches("--- crash at").count(), 2, "{log}");
        assert!(log.contains("boom in a test"));
        assert!(log.contains("crash.rs"), "the place");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
