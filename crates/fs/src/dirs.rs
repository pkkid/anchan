//! Where Shade keeps its data and config.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use shade_core::app::{APP_ID, APP_NAME, BIN_NAME};
use shade_core::{Error, ErrorCode, Result};

use crate::atomic::create_dir_all;

/// Overrides the data dir when set to an absolute path. For tests and portable installs.
pub const DATA_DIR_ENV: &str = "SHADE_DATA_DIR";

/// Overrides the config dir when set to an absolute path. For tests and portable installs.
pub const CONFIG_DIR_ENV: &str = "SHADE_CONFIG_DIR";

/// Overrides the Pictures dir when set to an absolute path. For tests and portable installs.
pub const PICTURES_DIR_ENV: &str = "SHADE_PICTURES_DIR";

/// The folder inside the Pictures dir that Snap saves into.
pub const SCREENSHOTS_FOLDER: &str = "Screenshots";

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
///
/// The user's Pictures dir, where Snap saves, is found by [`AppDirs::from_env`] too:
/// `XDG_PICTURES_DIR` from `user-dirs.dirs` on Linux (else `~/Pictures`), `~/Pictures` on
/// macOS and `%USERPROFILE%\Pictures` on Windows; `SHADE_PICTURES_DIR` wins. [`AppDirs::new`]
/// has none until [`AppDirs::with_pictures_dir`] sets one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    data: PathBuf,
    config: PathBuf,
    pictures: Option<PathBuf>,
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
            pictures: None,
        }
    }

    /// The same dirs with `pictures` as the Pictures dir.
    pub fn with_pictures_dir(mut self, pictures: impl Into<PathBuf>) -> Self {
        self.pictures = Some(pictures.into());
        self
    }

    /// The platform dirs for this user, honouring the overrides above.
    ///
    /// Fails with `unsupported` when the environment names no home directory.
    pub fn from_env() -> Result<Self> {
        let env = |key: &str| std::env::var_os(key);
        let mut dirs = Self::resolve(Platform::CURRENT, env)?;
        dirs.pictures = resolve_pictures(Platform::CURRENT, env, |path| {
            crate::atomic::read_limited(path, USER_DIRS_LIMIT)
                .ok()
                .and_then(|c| String::from_utf8(c.bytes).ok())
        });
        Ok(dirs)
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
            return Ok(AppDirs::new(data, config));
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
        Ok(AppDirs::new(
            data_override.unwrap_or(data),
            config_override.unwrap_or(config),
        ))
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

    /// The user's Pictures dir, if one is known.
    pub fn pictures_dir(&self) -> Option<&Path> {
        self.pictures.as_deref()
    }

    /// Where Snap saves a screenshot that has no file yet: `<Pictures>/Screenshots`. It is not
    /// created here; the save does that.
    pub fn screenshots_dir(&self) -> Option<PathBuf> {
        self.pictures.as_ref().map(|p| p.join(SCREENSHOTS_FOLDER))
    }

    /// Create the data, config and backups dirs if they are missing.
    pub fn ensure(&self) -> Result<()> {
        create_dir_all(&self.data)?;
        create_dir_all(&self.backups_dir())
    }
}

/// The most bytes of `user-dirs.dirs` read; the real file is well under 1 KiB.
const USER_DIRS_LIMIT: u64 = 64 * 1024;

/// The Pictures dir for `platform`, reading variables through `env` and files through `read`.
/// `None` when no home directory is set and no override is.
pub(crate) fn resolve_pictures(
    platform: Platform,
    env: impl Fn(&str) -> Option<OsString>,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<PathBuf> {
    let abs = |key: &str| env(key).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(p) = abs(PICTURES_DIR_ENV) {
        return Some(p);
    }
    match platform {
        Platform::Linux => {
            let home = abs("HOME")?;
            let config = abs("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
            read(&config.join("user-dirs.dirs"))
                .and_then(|text| xdg_pictures(&text, &home))
                .or_else(|| Some(home.join("Pictures")))
        }
        Platform::MacOs => abs("HOME").map(|h| h.join("Pictures")),
        Platform::Windows => abs("USERPROFILE").map(|h| h.join("Pictures")),
    }
}

/// `XDG_PICTURES_DIR` from a `user-dirs.dirs` file: `"$HOME/..."` or an absolute path in
/// double quotes. A value that is just `$HOME` means the user turned the folder off, so it
/// reads as unset, as does anything else.
fn xdg_pictures(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().rev().find_map(|line| {
        line.trim()
            .strip_prefix("XDG_PICTURES_DIR=")
            .map(str::trim)
            .and_then(|v| v.strip_prefix('"'))
            .and_then(|v| v.strip_suffix('"'))
    })?;
    let (base, rest) = match value.strip_prefix("$HOME") {
        Some(rest) => (home.to_path_buf(), rest.strip_prefix('/')?),
        None => (PathBuf::new(), value),
    };
    // Escapes and other variables are not supported; refuse rather than guess.
    if rest.is_empty() || rest.contains(['\\', '$']) {
        return None;
    }
    let path = base.join(rest);
    path.is_absolute().then_some(path)
}

/// The file name Snap gives a new screenshot taken at `time`, in UTC:
/// `Screenshot 2026-11-29 14-03-22.<ext>`.
pub fn screenshot_file_name(time: SystemTime, ext: &str) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = crate::trash::civil_from_days(days);
    format!(
        "Screenshot {y:04}-{m:02}-{d:02} {:02}-{:02}-{:02}.{ext}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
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

    fn pictures(platform: Platform, vars: &[(&str, &str)], file: Option<&str>) -> Option<PathBuf> {
        let map: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        resolve_pictures(
            platform,
            |key| map.get(key).cloned(),
            |path| {
                assert!(path.ends_with("user-dirs.dirs"), "{}", path.display());
                file.map(str::to_owned)
            },
        )
    }

    #[cfg(unix)]
    #[test]
    fn linux_pictures_follow_user_dirs() {
        let home = [("HOME", "/home/u")];
        let p = |file| pictures(Platform::Linux, &home, file);
        assert_eq!(p(None), Some(PathBuf::from("/home/u/Pictures")));
        let file =
            "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n";
        assert_eq!(p(Some(file)), Some(PathBuf::from("/home/u/Bilder")));
        assert_eq!(
            p(Some("XDG_PICTURES_DIR=\"/media/pics\"")),
            Some(PathBuf::from("/media/pics"))
        );
        // Turned off, relative, escaped or using other variables: the default.
        for odd in [
            "XDG_PICTURES_DIR=\"$HOME\"",
            "XDG_PICTURES_DIR=\"$HOME/\"",
            "XDG_PICTURES_DIR=\"pics\"",
            "XDG_PICTURES_DIR=\"$HOME/My\\ Pics\"",
            "XDG_PICTURES_DIR=\"$OTHER/pics\"",
            "XDG_PICTURES_DIR=$HOME/unquoted",
        ] {
            assert_eq!(
                p(Some(odd)),
                Some(PathBuf::from("/home/u/Pictures")),
                "{odd}"
            );
        }
        assert_eq!(pictures(Platform::Linux, &[], None), None);
        assert_eq!(
            pictures(
                Platform::Linux,
                &[("HOME", "/home/u"), (PICTURES_DIR_ENV, "/p")],
                Some("XDG_PICTURES_DIR=\"/x\"")
            ),
            Some(PathBuf::from("/p"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn macos_and_windows_pictures() {
        assert_eq!(
            pictures(Platform::MacOs, &[("HOME", "/Users/u")], None),
            Some(PathBuf::from("/Users/u/Pictures"))
        );
        assert_eq!(
            pictures(Platform::Windows, &[("USERPROFILE", "/c/u")], None),
            Some(PathBuf::from("/c/u/Pictures"))
        );
        assert_eq!(pictures(Platform::Windows, &[("HOME", "/h")], None), None);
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
