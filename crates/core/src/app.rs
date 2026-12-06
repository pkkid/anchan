//! The names every platform integration uses for Anchan.
//!
//! These are fixed by docs/product.md §5. Changing one breaks portal permissions, desktop
//! entries and single-instance hand-off for existing installs, so treat them as stable.

/// Reverse-DNS application id. Desktop entry, AppStream id, Flatpak id and icon name.
pub const APP_ID: &str = "io.github.pkkid.Anchan";

/// Well-known D-Bus name owned by the running instance (single instance on Linux).
pub const DBUS_NAME: &str = APP_ID;

/// D-Bus object path that matches [`DBUS_NAME`].
pub const DBUS_PATH: &str = "/io/github/pkkid/Anchan";

/// Human-readable product name.
pub const APP_NAME: &str = "Anchan";

/// Name of the executable, as used in CLI lines and desktop entries.
pub const BIN_NAME: &str = "anchan";

/// Product version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_constants_agree() {
        // The app id is reverse DNS with valid segments.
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
        // The D-Bus name is the app id, and the path matches it.
        assert_eq!(DBUS_NAME, APP_ID);
        assert_eq!(DBUS_PATH, format!("/{}", DBUS_NAME.replace('.', "/")));
        // The app id ends with the app name, and the binary is its lower case.
        assert!(APP_ID.ends_with(&format!(".{APP_NAME}")));
        assert_eq!(BIN_NAME, APP_NAME.to_lowercase());
        assert!(!VERSION.is_empty());
    }
}
