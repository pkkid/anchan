//! Where Shade keeps its data and config.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use shade_core::app::{APP_ID, APP_NAME, BIN_NAME};
use shade_core::{Error, ErrorCode, Result};

use crate::atomic::create_dir_all;

/// Overrides the data dir when set to an absolute path. For tests and portable installs.
pub const DATA_DIR_ENV: &str = "SHADE_DATA_DIR";

/// Overrides the config dir when set to an absolute path. For tests and portable installs.
pub const CONFIG_DIR_ENV: &str = "SHADE_CONFIG_DIR";

/// The config file's name, the same on every platform.
pub const CONFIG_FILE: &str = "shade.json";

/// The data dir (user files) and config dir (`shade.json` and its backups) Shade uses.
///
/// [`AppDirs::from_env`] finds the platform dirs; [`AppDirs::new`] points them anywhere, which
/// is what tests do so they never touch the real user dirs.
///
/// | Platform | Data | Config |
/// |---|---|---|
/// | Linux | `$XDG_DATA_HOME/shade` (`~/.local/share/shade`) | `$XDG_CONFIG_HOME/shade` (`~/.config/shade`) |
/// | macOS | `~/Library/Application Support/io.github.pkkid.Shade` | the same |
/// | Windows | `%APPDATA%\Shade\data` | `%APPDATA%\Shade\config` |
///
/// `SHADE_DATA_DIR` and `SHADE_CONFIG_DIR` win over all of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    data: PathBuf,
    config: PathBuf,
}

/// Which platform's rules to follow. A parameter so every platform's rules test everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    pub(crate) const CURRENT: Platform = if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    };
}

impl AppDirs {
    /// Use exactly these dirs.
    pub fn new(data: impl Into<PathBuf>, config: impl Into<PathBuf>) -> Self {
        AppDirs {
            data: data.into(),
            config: config.into(),
        }
    }

    /// The platform dirs for this user, honouring the overrides above.
    ///
    /// Fails with `unsupported` when the environment names no home directory.
    pub fn from_env() -> Result<Self> {
        Self::resolve(Platform::CURRENT, |key| std::env::var_os(key))
    }

    /// The dirs for `platform`, reading variables through `env`.
    pub(crate) fn resolve(
        platform: Platform,
        env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self> {
        // Relative values are ignored, as the XDG spec asks for its own variables.
        let abs = |key: &str| env(key).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = || {
            abs("HOME")
                .ok_or_else(|| Error::new(ErrorCode::Unsupported, "no home directory is set"))
        };
        let (data_override, config_override) = (abs(DATA_DIR_ENV), abs(CONFIG_DIR_ENV));
        if let (Some(data), Some(config)) = (data_override.clone(), config_override.clone()) {
            return Ok(AppDirs { data, config });
        }
        let (data, config) = match platform {
            Platform::Linux => {
                let data = match abs("XDG_DATA_HOME") {
                    Some(p) => p,
                    None => home()?.join(".local").join("share"),
                };
                let config = match abs("XDG_CONFIG_HOME") {
                    Some(p) => p,
                    None => home()?.join(".config"),
                };
                (data.join(BIN_NAME), config.join(BIN_NAME))
            }
            Platform::MacOs => {
                let dir = home()?
                    .join("Library")
                    .join("Application Support")
                    .join(APP_ID);
                (dir.clone(), dir)
            }
            Platform::Windows => {
                let base = abs("APPDATA")
                    .ok_or_else(|| Error::new(ErrorCode::Unsupported, "APPDATA is not set"))?
                    .join(APP_NAME);
                (base.join("data"), base.join("config"))
            }
        };
        Ok(AppDirs {
            data: data_override.unwrap_or(data),
            config: config_override.unwrap_or(config),
        })
    }

    /// Where user data lives.
    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    /// Where `shade.json` and its backups live.
    pub fn config_dir(&self) -> &Path {
        &self.config
    }

    /// The one config file, settings and palettes together (docs/architecture.md §8).
    pub fn config_file(&self) -> PathBuf {
        self.config.join(CONFIG_FILE)
    }

    /// Rolling backups of the config file.
    pub fn backups_dir(&self) -> PathBuf {
        self.config.join("backups")
    }

    /// Create the data, config and backups dirs if they are missing.
    pub fn ensure(&self) -> Result<()> {
        create_dir_all(&self.data)?;
        create_dir_all(&self.backups_dir())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn resolve(platform: Platform, vars: &[(&str, &str)]) -> Result<AppDirs> {
        let map: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        AppDirs::resolve(platform, |key| map.get(key).cloned())
    }

    #[cfg(unix)]
    #[test]
    fn linux_follows_xdg() {
        let dirs = resolve(Platform::Linux, &[("HOME", "/home/u")]).unwrap();
        assert_eq!(dirs.data_dir(), Path::new("/home/u/.local/share/shade"));
        assert_eq!(dirs.config_dir(), Path::new("/home/u/.config/shade"));

        let dirs = resolve(
            Platform::Linux,
            &[
                ("HOME", "/home/u"),
                ("XDG_DATA_HOME", "/d"),
                ("XDG_CONFIG_HOME", "/c"),
            ],
        )
        .unwrap();
        assert_eq!(dirs.data_dir(), Path::new("/d/shade"));
        assert_eq!(dirs.config_file(), Path::new("/c/shade/shade.json"));
        assert_eq!(dirs.backups_dir(), Path::new("/c/shade/backups"));
    }

    #[cfg(unix)]
    #[test]
    fn relative_xdg_values_are_ignored() {
        let dirs = resolve(
            Platform::Linux,
            &[("HOME", "/home/u"), ("XDG_DATA_HOME", "rel")],
        )
        .unwrap();
        assert_eq!(dirs.data_dir(), Path::new("/home/u/.local/share/shade"));
    }

    #[cfg(unix)]
    #[test]
    fn macos_uses_application_support() {
        let dirs = resolve(Platform::MacOs, &[("HOME", "/Users/u")]).unwrap();
        let want = Path::new("/Users/u/Library/Application Support/io.github.pkkid.Shade");
        assert_eq!(dirs.data_dir(), want);
        assert_eq!(dirs.config_dir(), want);
        assert_eq!(dirs.config_file(), want.join("shade.json"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_uses_appdata() {
        let dirs = resolve(
            Platform::Windows,
            &[("APPDATA", r"C:\Users\u\AppData\Roaming")],
        )
        .unwrap();
        assert_eq!(
            dirs.data_dir(),
            Path::new(r"C:\Users\u\AppData\Roaming\Shade\data")
        );
        assert_eq!(
            dirs.config_dir(),
            Path::new(r"C:\Users\u\AppData\Roaming\Shade\config")
        );
        assert_eq!(
            dirs.config_file(),
            Path::new(r"C:\Users\u\AppData\Roaming\Shade\config\shade.json")
        );
    }

    #[test]
    fn overrides_win_and_missing_home_is_unsupported() {
        let tmp = crate::testing::TempDir::new("m1.2-dirs").unwrap();
        let data = tmp.path().join("data");
        let config = tmp.path().join("config");
        let data_s = data.to_string_lossy().into_owned();
        let config_s = config.to_string_lossy().into_owned();
        for platform in [Platform::Linux, Platform::MacOs, Platform::Windows] {
            let dirs = resolve(
                platform,
                &[
                    ("HOME", &data_s),
                    ("APPDATA", &data_s),
                    (DATA_DIR_ENV, &data_s),
                    (CONFIG_DIR_ENV, &config_s),
                ],
            )
            .unwrap();
            assert_eq!(dirs, AppDirs::new(&data, &config), "{platform:?}");
            // Both overrides set: no home directory is needed at all.
            let portable = resolve(
                platform,
                &[(DATA_DIR_ENV, &data_s), (CONFIG_DIR_ENV, &config_s)],
            )
            .unwrap();
            assert_eq!(portable, AppDirs::new(&data, &config), "{platform:?}");
            let err = resolve(platform, &[]).unwrap_err();
            assert_eq!(err.code, ErrorCode::Unsupported, "{platform:?}");
        }
    }

    #[test]
    fn ensure_creates_every_dir() {
        let tmp = crate::testing::TempDir::new("m1.2-ensure").unwrap();
        let dirs = AppDirs::new(tmp.path().join("data"), tmp.path().join("config"));
        dirs.ensure().unwrap();
        dirs.ensure().unwrap();
        assert!(dirs.data_dir().is_dir());
        assert!(dirs.backups_dir().is_dir());
        assert_eq!(dirs.backups_dir(), dirs.config_dir().join("backups"));
        assert!(dirs.config_dir().is_dir());
    }
}
