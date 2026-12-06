# anchan-fs

The only crate that writes files: atomic writes, data and config dirs, trash. Data safety
lives here (docs/architecture.md §9), so every other crate reads and writes through it.

| Item | What it does |
|---|---|
| `read`, `read_limited`, `version` | Read a whole file (capped, 256 MiB by default) and get its `Version`: absent, or present with a SHA-256 `ContentHash`. `version` streams the hash, so it has no cap. |
| `write` | Atomic replace: temp file beside the target, fsync, compare, rename, fsync the directory. Takes the `Version` the caller read and refuses if the file changed on disk. |
| `AppDirs` | Platform data and config dirs, plus `config_file` (`<config>/anchan.json`, settings and palettes) and `backups_dir` (`<config>/backups`). `AppDirs::new` points them anywhere. `pictures_dir` and `screenshots_dir` (`<Pictures>/Screenshots`, where Snap saves) come from `from_env` or `with_pictures_dir`. |
| `screenshot_file_name` | The dated name of a new screenshot, `Screenshot YYYY-MM-DD HH-MM-SS.png`, in UTC. |
| `Trash` | Moves files to the OS trash, never deletes. |
| `Backups` | Rolling copies of a file, keeping the newest N. |
| `testing::TempDir` | Self-removing scratch dirs, for any crate's tests. |

## Rules

- **Never overwrite what was not just read.** `write(path, bytes, &version)` checks the file
  still holds `version` right before the rename. Pass `Version::Absent` to create a file that
  must not exist yet. A mismatch is an `io` error whose message starts "changed on disk", and
  nothing is written. The check and the rename are not one atomic step, so a write landing in
  that gap of microseconds can still be lost; it never tears a file.
- **A crash leaves the old file or the new one.** The worst left behind is a stray
  `.<name>.<pid>.<n>.anchan-tmp` beside the target. Symlinks are followed and Unix permissions
  carry over to the new file (the Windows read-only flag does not).
- **Deletes go to the trash and are only ever renames.** On Linux that is the freedesktop.org
  Trash spec, implemented here: `~/.local/share/Trash` (honouring `XDG_DATA_HOME`), or
  `$topdir/.Trash/$uid` / `$topdir/.Trash-$uid` for files on other volumes, with a
  `.trashinfo` so the desktop can restore the file. macOS moves into `~/.Trash`. Windows has
  no Recycle Bin support yet and returns `unsupported`. When no trash can take a file in one
  rename, the call fails with `unsupported` and the file stays put. Nothing already in the
  trash is ever replaced: regular files are hard-linked into place (which fails if the name is
  taken) and then unlinked; directories and symlinks fall back to a check then a rename.
  Symlinks in the parent path are resolved first, so the recorded path and the volume are the
  real ones. Trash dirs Anchan creates are private (0700).
- **Deletion dates are UTC.** The trash spec asks for local time, which needs a time zone
  database; UTC keeps the crate pure Rust with no platform bindings.
- **Backups** of `blue.json` are `blue.json.<unix-ms>.bak` in one dir. A backup is skipped when
  the newest copy has the same bytes; copies past the limit are removed (they are Anchan's own
  spare copies, so they skip the trash).

## Dirs

| Platform | Data | Config |
|---|---|---|
| Linux | `$XDG_DATA_HOME/anchan` (`~/.local/share/anchan`) | `$XDG_CONFIG_HOME/anchan` (`~/.config/anchan`) |
| macOS | `~/Library/Application Support/io.github.pkkid.Anchan` | the same |
| Windows | `%APPDATA%\Anchan\data` | `%APPDATA%\Anchan\config` |

The config dir holds `anchan.json` and `backups/`. The file name is the same everywhere
(`CONFIG_FILE`).

`ANCHAN_DATA_DIR` and `ANCHAN_CONFIG_DIR` (absolute paths) override both, for tests that run the
binary and for portable installs.

The Pictures dir is `XDG_PICTURES_DIR` from `$XDG_CONFIG_HOME/user-dirs.dirs` on Linux (only
the `"$HOME/..."` and absolute forms; anything else falls back to `~/Pictures`), `~/Pictures`
on macOS and `%USERPROFILE%\Pictures` on Windows (folder redirection is not followed yet).
`ANCHAN_PICTURES_DIR` overrides it. `AppDirs::new` has no Pictures dir.

## Testing

Tests never touch the real user dirs or trash: they build `AppDirs::new`, `Trash::freedesktop`
and `Backups::new` over a `testing::TempDir`. Interrupted writes are tested with a fault
injection seam inside `src/atomic.rs` that only exists in this crate's own test build; it can
fail or simulate a crash at each step of a write.

Test it alone with `cargo test -p anchan-fs`.
