//! The config store (docs/architecture.md §8): one JSON file, `anchan.json` in the config dir,
//! that holds the settings and, later, the palettes. It is read and written only through
//! `anchan-fs`.
//!
//! ```json
//! {
//!   "version": 1,
//!   "settings": { "general": { "style": "dark" } },
//!   "palettes": { ... }
//! }
//! ```
//!
//! - Each top level key other than `version` is a section, owned by one module: `settings` by
//!   [`crate::settings`], `palettes` by the palette store. A section reads with
//!   [`Config::section`] and changes with [`Config::edit_section`], so one module never touches
//!   another's code.
//! - Keys Anchan does not know, at any depth, are kept as they are, in their order (serde_json
//!   with `preserve_order`). JSON has no comments, so none can survive.
//! - Each change re-reads the file, edits the one section and writes it back atomically with
//!   the version it read, so an edit made by hand or by another Anchan process is never lost.
//! - A file that is not valid JSON, not UTF-8, not an object, or over [`MAX_FILE_BYTES`] is
//!   never overwritten: reads see an empty config and [`Config::problem`] says why. The same
//!   holds for a file from a newer Anchan (a `version` above [`VERSION`]), which still reads.
//! - A change that would make the file larger than [`MAX_FILE_BYTES`] is refused before
//!   anything is written, so Anchan never saves a file it could not open again.
//! - Before the first change of a session, the file as it was is copied to the rolling
//!   backups (when the store has them), so a bad session can always be rolled back.

use std::path::{Path, PathBuf};

use anchan_core::{Clock, Error, ErrorCode, Result, SystemClock};
use anchan_fs::{AppDirs, Backups, Version};
use serde_json::{Map, Value, json};

/// The largest config file Anchan reads: 8 MiB, room for many palettes.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// The format version Anchan writes. A file with a higher one is read but not changed.
pub const VERSION: u64 = 1;

/// How many backups of `anchan.json` are kept.
pub const BACKUPS_KEPT: usize = 10;

/// The whole config of one session: backed by a JSON file, or in memory only.
#[derive(Debug)]
pub struct Config {
    path: Option<PathBuf>,
    root: Map<String, Value>,
    problem: Option<String>,
    backups: Option<Backups>,
    backed_up: bool,
}

impl Config {
    /// A config that lives in memory and is never saved.
    pub fn in_memory() -> Config {
        Config {
            path: None,
            root: Map::new(),
            problem: None,
            backups: None,
            backed_up: false,
        }
    }

    /// The config at `path`, with no backups.
    ///
    /// A missing file is an empty config; it is created on the first change. An unusable file
    /// loads as empty with a [`Config::problem`] and is never overwritten. Fails only when the
    /// file exists and cannot be read.
    pub fn open(path: impl Into<PathBuf>) -> Result<Config> {
        let path = path.into();
        let (_, loaded) = load(&path)?;
        let (root, problem) = match loaded {
            Ok(root) => {
                let problem = writable(&root).err().map(|e| e.message);
                (root, problem)
            }
            Err(e) => (Map::new(), Some(e.message)),
        };
        Ok(Config {
            path: Some(path),
            root,
            problem,
            backups: None,
            backed_up: false,
        })
    }

    /// The user's config: [`AppDirs::config_file`], backed up into [`AppDirs::backups_dir`].
    pub fn open_in(dirs: &AppDirs) -> Result<Config> {
        Ok(Config::open(dirs.config_file())?
            .with_backups(Backups::new(dirs.backups_dir(), BACKUPS_KEPT)))
    }

    /// Keeps rolling backups of the file in `backups`.
    pub fn with_backups(mut self, backups: Backups) -> Config {
        self.backups = Some(backups);
        self
    }

    /// The file behind this config, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Why the file cannot be changed: it is not valid JSON, too large, or from a newer Anchan.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The section `name` as last read or saved, or `None` when it is absent. It may be any
    /// JSON value; a section owner treats a non-object as empty.
    pub fn section(&self, name: &str) -> Option<&Value> {
        self.root.get(name)
    }

    /// Re-reads the file, hands section `name` (an object, created empty if absent) to
    /// `change`, and writes the result back with the version read.
    ///
    /// Nothing is written, and what [`Config::section`] returns stays as it was, when `change`
    /// fails, when the file cannot be used (see [`Config::problem`]), when the section holds
    /// something other than an object, or when the file would grow past [`MAX_FILE_BYTES`]
    /// (`io`: the other sections or hand-added keys take the room, not the change alone).
    /// Every other section and every key `change` leaves alone is kept as it was on disk.
    pub fn edit_section<T>(
        &mut self,
        name: &str,
        change: impl FnOnce(&mut Map<String, Value>) -> Result<T>,
    ) -> Result<T> {
        if name == "version" || name.is_empty() {
            return Err(Error::internal(format!("`{name}` is not a config section")));
        }
        let Some(path) = self.path.clone() else {
            let out = change(section_mut(&mut self.root, name)?)?;
            return Ok(out);
        };
        let (version, loaded) = load(&path)?;
        // A file that went bad since it was read: reads now show what open would.
        let mut root = match loaded {
            Ok(root) => root,
            Err(e) => {
                self.root = Map::new();
                self.problem = Some(e.message.clone());
                return Err(Error::new(
                    ErrorCode::Io,
                    format!(
                        "{}; fix or move it, Anchan will not overwrite it",
                        e.message
                    ),
                ));
            }
        };
        if let Err(e) = writable(&root) {
            self.problem = Some(e.message.clone());
            self.root = root;
            return Err(Error::new(
                ErrorCode::Io,
                format!("{}; Anchan will not overwrite it", e.message),
            ));
        }
        let before = root.clone();
        let had_section = root.contains_key(name);
        let out = change(section_mut(&mut root, name)?)?;
        if !had_section
            && root
                .get(name)
                .is_some_and(|v| v.as_object().is_some_and(Map::is_empty))
        {
            root.shift_remove(name);
        }
        if root == before {
            // Nothing changed: leave the file (and its layout) alone.
            self.root = root;
            self.problem = None;
            return Ok(out);
        }
        if !root.contains_key("version") {
            // Keep `version` first in a file Anchan starts.
            let mut fresh = Map::with_capacity(root.len() + 1);
            fresh.insert("version".into(), json!(VERSION));
            fresh.extend(root);
            root = fresh;
        }
        let mut text = serde_json::to_string_pretty(&root)
            .map_err(|e| Error::internal(format!("cannot write the config: {e}")))?;
        text.push('\n');
        // A file Anchan could not read back would lose every section on the next open.
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::new(
                ErrorCode::Io,
                format!(
                    "the config file would take {} bytes, over the {MAX_FILE_BYTES} Anchan reads; \
                     not saving. Remove some palettes, or keys added to {} by hand",
                    text.len(),
                    path.display()
                ),
            ));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            anchan_fs::create_dir_all(dir)?;
        }
        self.backup_once(&path, &SystemClock)?;
        anchan_fs::write(&path, text.as_bytes(), &version)?;
        self.root = root;
        self.problem = None;
        Ok(out)
    }

    /// Backs the file up before the first write of this session. Later writes in the same
    /// session are not backed up: a backup holds the state a session started from.
    fn backup_once(&mut self, path: &Path, clock: &dyn Clock) -> Result<()> {
        if self.backed_up {
            return Ok(());
        }
        if let Some(backups) = &self.backups {
            backups.backup(path, clock)?;
        }
        self.backed_up = true;
        Ok(())
    }
}

/// The object at `root[name]`, created empty if absent. Refuses to replace anything else: it
/// may be data Anchan does not understand.
fn section_mut<'a>(
    root: &'a mut Map<String, Value>,
    name: &str,
) -> Result<&'a mut Map<String, Value>> {
    root.entry(name)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Io,
                format!("the config file has a value at `{name}`, not an object; not changing it"),
            )
        })
}

/// Whether Anchan may write a file holding `root`: its `version` is absent or one Anchan knows.
fn writable(root: &Map<String, Value>) -> Result<()> {
    match root.get("version") {
        None => Ok(()),
        Some(v) => match v.as_u64() {
            Some(n) if (1..=VERSION).contains(&n) => Ok(()),
            Some(n) if n > VERSION => Err(Error::new(
                ErrorCode::Io,
                format!(
                    "the config file is version {n}, from a newer Anchan (this one writes {VERSION})"
                ),
            )),
            _ => Err(Error::new(
                ErrorCode::Io,
                format!("the config file has `version` {v}, not a whole number from 1"),
            )),
        },
    }
}

/// Reads and parses `path`. The outer error is an unreadable file; the inner one is a file
/// Anchan cannot use.
fn load(path: &Path) -> Result<(Version, Result<Map<String, Value>>)> {
    let contents = match anchan_fs::read_limited(path, MAX_FILE_BYTES) {
        Ok(contents) => contents,
        Err(e) if e.code == ErrorCode::NotFound => return Ok((Version::Absent, Ok(Map::new()))),
        // Too large: treat it like any file Anchan cannot use, and never overwrite it.
        Err(e) if e.code == ErrorCode::BadParams => {
            let version = anchan_fs::version(path)?;
            return Ok((version, Err(Error::new(ErrorCode::Io, e.message))));
        }
        Err(e) => return Err(e),
    };
    let invalid = |why: String| {
        Error::new(
            ErrorCode::Io,
            format!("{} is not valid JSON: {}", path.display(), why.trim()),
        )
    };
    let parsed = std::str::from_utf8(&contents.bytes)
        .map_err(|e| invalid(e.to_string()))
        .and_then(|text| serde_json::from_str::<Value>(text).map_err(|e| invalid(e.to_string())))
        .and_then(|value| match value {
            Value::Object(map) => Ok(map),
            _ => Err(invalid("the top level is not an object".into())),
        });
    Ok((contents.version, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::ManualClock;
    use anchan_fs::testing::TempDir;

    fn temp() -> (TempDir, PathBuf) {
        let dir = TempDir::new("m1.9-fix2-config").unwrap();
        let path = dir.path().join("config").join("anchan.json");
        (dir, path)
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_new_file_is_pretty_with_version_first_and_a_trailing_newline() {
        let (_dir, path) = temp();
        let mut c = Config::open(&path).unwrap();
        assert!(!path.exists(), "opening must not create the file");
        c.edit_section("palettes", |s| {
            s.insert("blue".into(), json!([1, 2]));
            Ok(())
        })
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "{\n  \"version\": 1,\n  \"palettes\": {\n    \"blue\": [\n      1,\n      2\n    ]\n  }\n}\n"
        );
        assert_eq!(c.section("palettes").unwrap(), &json!({"blue": [1, 2]}));
    }

    #[test]
    fn unknown_keys_and_their_order_survive_an_edit() {
        let (_dir, path) = temp();
        let original = r#"{"zeta": {"b": 1, "a": [true, null, "x"]}, "version": 1, "alpha": "keep", "settings": {"z": 1, "a": {"n": 2}}}"#;
        write(&path, original);
        let mut c = Config::open(&path).unwrap();
        c.edit_section("settings", |s| {
            s.insert("m".into(), json!("new"));
            Ok(())
        })
        .unwrap();
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let keys: Vec<&String> = back.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["zeta", "version", "alpha", "settings"]);
        assert_eq!(back["zeta"], json!({"b": 1, "a": [true, null, "x"]}));
        let inner: Vec<&String> = back["zeta"].as_object().unwrap().keys().collect();
        assert_eq!(inner, ["b", "a"]);
        assert_eq!(back["alpha"], "keep");
        let settings: Vec<&String> = back["settings"].as_object().unwrap().keys().collect();
        assert_eq!(settings, ["z", "a", "m"]);
    }

    #[test]
    fn a_sibling_section_written_by_another_writer_survives() {
        let (_dir, path) = temp();
        let mut mine = Config::open(&path).unwrap();
        mine.edit_section("settings", |s| {
            s.insert("x".into(), json!(1));
            Ok(())
        })
        .unwrap();
        // Another writer (the palette store in another process) adds its section.
        let mut theirs = Config::open(&path).unwrap();
        theirs
            .edit_section("palettes", |s| {
                s.insert("blue".into(), json!({"colors": ["#00f"]}));
                Ok(())
            })
            .unwrap();
        mine.edit_section("settings", |s| {
            s.insert("y".into(), json!(2));
            Ok(())
        })
        .unwrap();
        let again = Config::open(&path).unwrap();
        assert_eq!(
            again.section("palettes").unwrap(),
            &json!({"blue": {"colors": ["#00f"]}})
        );
        assert_eq!(again.section("settings").unwrap(), &json!({"x": 1, "y": 2}));
        assert_eq!(mine.section("palettes"), again.section("palettes"));
    }

    #[test]
    fn unusable_files_are_never_overwritten() {
        let (_dir, path) = temp();
        let cases: [(&[u8], &str); 6] = [
            (b"{\"settings\": ", "not valid JSON"),
            (b"[1, 2]", "not an object"),
            (&[0xff, 0xfe, b'{', b'}'], "not valid JSON"),
            (b"{\"version\": 2}", "newer Anchan"),
            (b"{\"version\": \"1\"}", "not a whole number"),
            (b"{\"version\": 0}", "not a whole number"),
        ];
        for (bytes, why) in cases {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
            let mut c = Config::open(&path).unwrap();
            assert!(
                c.problem().unwrap().contains(why),
                "{why}: {:?}",
                c.problem()
            );
            let err = c.edit_section("settings", |_| Ok(())).unwrap_err();
            assert_eq!(err.code, ErrorCode::Io);
            assert!(
                err.message.contains("will not overwrite"),
                "{}",
                err.message
            );
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        // A newer file still reads.
        write(&path, r#"{"version": 9, "settings": {"a": 1}}"#);
        assert_eq!(
            Config::open(&path).unwrap().section("settings").unwrap(),
            &json!({"a": 1})
        );
    }

    #[test]
    fn oversized_files_are_never_overwritten() {
        let (_dir, path) = temp();
        let big = format!(
            "{{\"x\": \"{}\"}}",
            "a".repeat(usize::try_from(MAX_FILE_BYTES).unwrap())
        );
        write(&path, &big);
        let mut c = Config::open(&path).unwrap();
        assert!(
            c.problem().unwrap().contains("larger than"),
            "{:?}",
            c.problem()
        );
        assert_eq!(
            c.edit_section("settings", |_| Ok(())).unwrap_err().code,
            ErrorCode::Io
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), big.len() as u64);
    }

    #[test]
    fn a_section_that_is_not_an_object_is_left_alone() {
        let (_dir, path) = temp();
        write(&path, "{\"palettes\": 3}\n");
        let mut c = Config::open(&path).unwrap();
        let err = c.edit_section("palettes", |_| Ok(())).unwrap_err();
        assert!(err.message.contains("`palettes`"), "{}", err.message);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"palettes\": 3}\n"
        );
        // Another section still saves, and the odd one is kept.
        c.edit_section("settings", |s| {
            s.insert("a".into(), json!(1));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            Config::open(&path).unwrap().section("palettes").unwrap(),
            &json!(3)
        );
        assert!(c.edit_section("version", |_| Ok(())).is_err());
    }

    #[test]
    fn a_failed_change_writes_nothing() {
        let (_dir, path) = temp();
        write(&path, "{\"settings\": {}}");
        let mut c = Config::open(&path).unwrap();
        let err = c
            .edit_section("settings", |s| {
                s.insert("x".into(), json!(1));
                Err::<(), _>(Error::bad_params("no"))
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"settings\": {}}"
        );
        assert_eq!(c.section("settings").unwrap(), &json!({}));
    }

    #[test]
    fn the_first_change_of_a_session_backs_up_the_file_it_replaces() {
        let dir = TempDir::new("m1.9-fix2-config").unwrap();
        let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
        assert_eq!(
            dirs.config_file(),
            dir.path().join("config").join("anchan.json")
        );
        let file = dirs.config_file();
        let backups = Backups::new(dirs.backups_dir(), BACKUPS_KEPT);

        // Creating the file has nothing to back up.
        let mut c = Config::open_in(&dirs).unwrap();
        c.edit_section("settings", |s| {
            s.insert("a".into(), json!(1));
            Ok(())
        })
        .unwrap();
        assert!(backups.list(&file).unwrap().is_empty());

        // A new session backs up what it started from, once.
        let started = std::fs::read(&file).unwrap();
        let mut c = Config::open_in(&dirs).unwrap();
        for n in 2..5 {
            c.edit_section("settings", |s| {
                s.insert("a".into(), json!(n));
                Ok(())
            })
            .unwrap();
        }
        let list = backups.list(&file).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(std::fs::read(&list[0]).unwrap(), started);

        // The clock seam: a session backup never sorts before an older one.
        let mut c = Config::open(&file).unwrap().with_backups(backups.clone());
        c.backup_once(&file, &ManualClock::default()).unwrap();
        assert_eq!(backups.list(&file).unwrap().len(), 2);
    }

    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let (_dir, path) = temp();
        let mut c = Config::open(&path).unwrap();
        c.edit_section("settings", |_| Ok(())).unwrap();
        assert!(!path.exists(), "a no-op must not create the file");
        let hand = "{\"settings\":{\"a\":1}}";
        write(&path, hand);
        c.edit_section("settings", |s| {
            s.insert("a".into(), json!(1));
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), hand);
        assert_eq!(c.section("settings").unwrap(), &json!({"a": 1}));
    }

    #[test]
    fn a_file_that_goes_bad_after_open_shows_up_as_a_problem() {
        let (_dir, path) = temp();
        write(&path, "{\"settings\": {\"a\": 1}}");
        let mut c = Config::open(&path).unwrap();
        assert!(c.problem().is_none());
        write(&path, "{ broken");
        let err = c.edit_section("settings", |_| Ok(())).unwrap_err();
        assert!(err.message.contains("fix or move it"), "{}", err.message);
        assert!(c.problem().unwrap().contains("not valid JSON"));
        assert!(c.section("settings").is_none());

        write(&path, "{\"version\": 7, \"settings\": {\"a\": 2}}");
        let err = c.edit_section("settings", |_| Ok(())).unwrap_err();
        assert!(!err.message.contains("fix"), "{}", err.message);
        assert!(c.problem().unwrap().contains("newer Anchan"));
        assert_eq!(c.section("settings").unwrap(), &json!({"a": 2}));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"version\": 7, \"settings\": {\"a\": 2}}"
        );
    }

    /// Adds a hand-written `pad` string to the file so that Anchan's own pretty form of it is
    /// `slack` bytes under [`MAX_FILE_BYTES`].
    fn pad_to_cap(path: &Path, slack: usize) {
        let mut root: Map<String, Value> = if path.exists() {
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        } else {
            Map::new()
        };
        root.insert("pad".into(), json!(""));
        let size = serde_json::to_string_pretty(&root).unwrap().len() + 1;
        let cap = usize::try_from(MAX_FILE_BYTES).unwrap();
        root.insert("pad".into(), json!("p".repeat(cap - size - slack)));
        let mut text = serde_json::to_string_pretty(&root).unwrap();
        text.push('\n');
        assert_eq!(text.len(), cap - slack);
        write(path, &text);
    }

    fn unpad(path: &Path) {
        let mut root: Map<String, Value> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        root.shift_remove("pad");
        write(path, &serde_json::to_string_pretty(&root).unwrap());
    }

    #[test]
    fn a_change_that_would_pass_the_read_limit_is_refused() {
        let (_dir, path) = temp();
        write(&path, "{\"version\": 1, \"settings\": {\"a\": 1}}");
        pad_to_cap(&path, 10);
        let on_disk = std::fs::read(&path).unwrap();
        let mut c = Config::open(&path).unwrap();
        assert!(c.problem().is_none());

        let err = c
            .edit_section("settings", |s| {
                s.insert("long".into(), json!("x".repeat(100)));
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert!(err.message.contains("over the"), "{}", err.message);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            on_disk,
            "the file is unchanged"
        );
        assert_eq!(c.section("settings").unwrap(), &json!({"a": 1}));
        assert!(c.problem().is_none(), "the file itself is still fine");

        // A change that fits right up to the limit still saves, and the file still opens.
        c.edit_section("settings", |s| {
            s.insert("a".into(), json!(1234567890));
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), MAX_FILE_BYTES - 1);
        let again = Config::open(&path).unwrap();
        assert!(again.problem().is_none());
        assert_eq!(
            again.section("settings").unwrap(),
            &json!({"a": 1234567890})
        );
    }

    #[test]
    fn palette_edits_undo_and_redo_that_would_pass_the_limit_fail_cleanly() {
        use crate::{History, Session};
        let (_dir, path) = temp();
        let mut s = Session::new()
            .unwrap()
            .with_config(Config::open(&path).unwrap());
        let create = json!({"name": "Alpha", "colors": ["#ff0000"]});

        // A create that would pass the limit: refused, nothing recorded or written.
        write(&path, "{\"version\": 1}");
        pad_to_cap(&path, 20);
        let on_disk = std::fs::read(&path).unwrap();
        let err = s.execute("palette.create", create.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io, "{}", err.message);
        assert_eq!(std::fs::read(&path).unwrap(), on_disk);
        assert_eq!(s.undo().undo_len(History::Palette), 0);
        assert!(s.config().section("palettes").is_none());

        // Redo of the create, once the file has filled up: fails and stays on the stack.
        unpad(&path);
        s.execute("palette.create", create).unwrap();
        s.execute("palette.undo", json!({})).unwrap();
        let undone = s.config().section("palettes").cloned();
        pad_to_cap(&path, 20);
        let on_disk = std::fs::read(&path).unwrap();
        let err = s.execute("palette.redo", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io, "{}", err.message);
        assert_eq!(std::fs::read(&path).unwrap(), on_disk);
        assert_eq!(s.undo().redo_len(History::Palette), 1);
        assert_eq!(s.config().section("palettes").cloned(), undone);
        unpad(&path);
        s.execute("palette.redo", json!({})).unwrap();

        // Undo of a delete, the same way.
        s.execute("palette.delete", json!({"name": "Alpha", "confirm": true}))
            .unwrap();
        let undo_len = s.undo().undo_len(History::Palette);
        pad_to_cap(&path, 20);
        let on_disk = std::fs::read(&path).unwrap();
        let err = s.execute("palette.undo", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io, "{}", err.message);
        assert_eq!(std::fs::read(&path).unwrap(), on_disk);
        assert_eq!(s.undo().undo_len(History::Palette), undo_len);
        unpad(&path);
        s.execute("palette.undo", json!({})).unwrap();
        let names = s.execute("palette.list", json!({})).unwrap()["palettes"].clone();
        assert!(names.to_string().contains("Alpha"), "{names}");
    }

    #[test]
    fn in_memory_edits_stay_in_memory() {
        let mut c = Config::in_memory();
        c.edit_section("settings", |s| {
            s.insert("a".into(), json!(1));
            Ok(())
        })
        .unwrap();
        assert_eq!(c.section("settings").unwrap(), &json!({"a": 1}));
        assert!(c.path().is_none());
        assert!(c.edit_section("", |_| Ok(())).is_err());
    }
}
