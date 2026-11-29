//! The names every platform integration uses for Shade.
//!
//! These are fixed by docs/product.md §5. Changing one breaks portal permissions, desktop
//! entries and single-instance hand-off for existing installs, so treat them as stable.

/// Reverse-DNS application id. Desktop entry, AppStream id, Flatpak id and icon name.
pub const APP_ID: &str = "io.github.pkkid.Shade";

/// Well-known D-Bus name owned by the running instance (single instance on Linux).
pub const DBUS_NAME: &str = APP_ID;

/// D-Bus object path that matches [`DBUS_NAME`].
pub const DBUS_PATH: &str = "/io/github/pkkid/Shade";

/// Human-readable product name.
pub const APP_NAME: &str = "Shade";

/// Name of the executable, as used in CLI lines and desktop entries.
pub const BIN_NAME: &str = "shade";

/// Product version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_is_reverse_dns_with_valid_segments() {
        let segments: Vec<&str> = APP_ID.split('.').collect();
        assert!(segments.len() >= 3);
        for segment in segments {
            let mut chars = segment.chars();
            let first = chars.next();
            assert!(first.is_some_and(|c| c.is_ascii_alphabetic()), "{segment}");
            assert!(
                chars.all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{segment}"
            );
        }
        assert!(APP_ID.len() <= 255);
    }

    #[test]
    fn dbus_name_is_the_app_id() {
        assert_eq!(DBUS_NAME, APP_ID);
    }

    #[test]
    fn dbus_path_matches_the_name() {
        assert_eq!(DBUS_PATH, format!("/{}", DBUS_NAME.replace('.', "/")));
    }

    #[test]
    fn app_id_ends_with_the_app_name() {
        assert!(APP_ID.ends_with(&format!(".{APP_NAME}")));
        assert_eq!(BIN_NAME, APP_NAME.to_lowercase());
    }

    #[test]
    fn version_is_not_empty() {
        assert!(!VERSION.is_empty());
    }
}
