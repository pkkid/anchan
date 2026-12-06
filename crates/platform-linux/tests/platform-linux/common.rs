//! Helpers shared by the portal test modules: the failure table every service maps the same
//! way, and child test processes whose session bus leads nowhere.

use anchan_core::ErrorCode;
use anchan_platform_linux::Failure;

/// Every portal failure the services must tell apart, with the code each maps to.
pub fn failures() -> [(Failure, ErrorCode); 4] {
    [
        (Failure::Cancelled, ErrorCode::Cancelled),
        (Failure::Refused("no".into()), ErrorCode::PermissionDenied),
        (Failure::Missing("no portal".into()), ErrorCode::Unsupported),
        (Failure::Bus("dropped".into()), ErrorCode::Io),
    ]
}

/// The session bus address the child checks run with. Nothing listens there.
const NO_BUS: &str = "unix:path=/nonexistent/anchan-M2.11-bus";
/// What a child check prints once it really ran against [`NO_BUS`].
const RAN: &str = "anchan-no-bus-check-ran";

/// Whether this process runs with the [`NO_BUS`] address. Child checks do nothing otherwise,
/// so running them in the normal test run (or with `--include-ignored`) never reaches the
/// live session.
pub fn without_bus() -> bool {
    std::env::var("DBUS_SESSION_BUS_ADDRESS").is_ok_and(|a| a == NO_BUS)
}

/// Marks a child check as having run; the parent looks for this line.
pub fn ran() {
    println!("{RAN}");
}

/// Runs `test` alone in a child test process whose session bus address leads nowhere, so a
/// real portal service fails with `unsupported` and no dialog can open. Answers whether it
/// passed and really ran, with its output.
pub fn in_child_without_bus(test: &str) -> std::io::Result<(bool, String)> {
    let out = std::process::Command::new(std::env::current_exe()?)
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env("DBUS_SESSION_BUS_ADDRESS", NO_BUS)
        .output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((out.status.success() && text.contains(RAN), text))
}
