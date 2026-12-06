# anchan

The Anchan desktop binary and the CLI in one executable. The CLI is thin: `src/cli.rs` parses
arguments, runs commands on one headless `Session` through `Session::execute_envelope`, and
prints each envelope as one line of JSON. It has no logic of its own.

```sh
anchan --version                       # anchan 0.1.0 (io.github.pkkid.Anchan)
anchan commands [--filter <text>]      # the registry with each command's params schema
anchan run <id> [--params <json>] [--confirm] [--screen <png>]
anchan run <script.jsonl | -> [--keep-going] [--screen <png>]
anchan mcp [--screen <png>]            # MCP server on stdin and stdout
anchan pick [--window | --mini] [--screen <png>]   # the shortcut line (src/launch.rs)
anchan snap [--area | --window | --screen] [--delay <s>] [--pointer]   # capture
anchan snap --open <file>              # open a file in Snap
anchan ruler [--horizontal | --vertical]   # show the ruler
anchan serve [--screen <png>]          # headless primary for tests
```

- `anchan commands` is `app.commands`: `{"ok": true, "result": {"commands": [...]}}`.
- `anchan run <id>` prints the envelope `{"ok": true, "result": ...}` or
  `{"ok": false, "error": {"code", "message", "suggestions"?}}`. `--params` is JSON (absent
  means `{}`); `--confirm` adds `"confirm": true`, which `Destructive` commands require.
- A target ending in `.jsonl`, or `-` for stdin, is a script: one `{"id", "params"?}` object
  per line, blank lines skipped, one envelope line printed per step. It stops at the first
  failing step unless `--keep-going`, and after `app.quit`. A malformed line prints a
  `bad_params` envelope naming the line.
- `--screen <png>` gives the session a Fixture screen (`anchan_platform::Fixture`), so capture
  and pick commands work without a desktop.
- `anchan mcp` serves every command as an MCP tool over stdio on one session, until stdin
  closes or `app.quit` runs. stdout carries only protocol messages; logs go to stderr. See
  [crates/mcp/README.md](../../crates/mcp/README.md). It exits `0` when stdin closes, `1` if
  stdout fails, `2` for a usage error.
- `anchan run` and `anchan mcp` open the user's config (`anchan.json` in the config dir, moved
  by `ANCHAN_CONFIG_DIR`), so settings and palettes changed through them persist. A config
  that cannot be read is a usage error (`cannot start: ...`).
- Exit codes: `0` when every step succeeds, `1` when a command fails, `2` for usage errors
  (unknown subcommand or option, invalid `--params` JSON, an unreadable script or `--screen`
  file). Usage errors print to stderr and nothing to stdout.

## Launch (`src/launch.rs`)

A shortcut line is one command, a `Launch`: `anchan pick` is `pick.eyedropper` (the loupe, or GNOME's picker when `pick.magnifier` is off), `--window` is
`app.open { tool: pick, mode: full }` and `--mini` is `app.open { tool: pick, mode: mini }`.

- **Single instance** first (`launch::settle`). The transport is `Single`: D-Bus name
  ownership (`DbusInstance::session()`) on Linux, or the control channel
  (`ControlInstance`) when `ANCHAN_INSTANCE=control` or when there is no session bus. It is
  held by the launch, apart from the session's `Platform`.
- **Secondary:** the command is forwarded and the primary's envelope printed as one line;
  exit `0` when it is ok, else `1`. A forward that fails with `io` (the primary died) settles
  once more with a fresh instance, so a stale primary is replaced; a live primary that keeps
  failing is reported (exit `2`), never raced by a second one.
- **Primary, with the UI** (no `--screen`): a session on `anchan_platform_linux::platform()`
  with the system clock, the user's config and the screenshots dir as the save dir. It runs
  the command first (an `app.open` just after `AnchanApp::new` made that window), then runs
  `anchan_ui::AnchanApp` until the last window closes. `anchan pick` shows only the loupe (the main window stays hidden). Each frame the
  host answers forwarded requests through `AnchanApp::run`; a command that can block on the
  desktop is queued for the next frame and answered `{"ok": true, "result": {"queued": id}}`.
- **Primary, headless** (`--screen`): a Fixture session and no window. It prints the
  command's envelope, then answers forwarded requests while the loupe stays open, and exits
  when it closes (or on `app.quit`).
- `anchan serve` is a headless primary that keeps serving until `app.quit` (see
  docs/development.md).

`anchan snap --area | --window | --screen` is `snap.capture` (`--delay` seconds become
`delay_ms`), run before a new UI primary shows anything; the UI then starts with the windows
the capture asked for (the Snap editor, per `snap.after_capture.open_editor`).
`anchan snap --open FILE` is `snap.open` with the path made absolute, run in a new primary's
Snap window. `anchan snap` alone is `app.open { tool: snap }`. Its `--screen` is the capture
mode, so a headless Snap runs on `anchan serve --screen <png>`. `anchan ruler [--horizontal |
--vertical]` is `ruler.show` (with the orientation, if given), run in a new primary's ruler
window with no main window shown; a headless primary answers it `unsupported`.

A new shortcut line is one arm in `cli::parse` that builds a `Launch` (`Launch::open(tool)` or
`Launch::command(id, params)`); `cli::dispatch` already runs every `Action::Launch`. A new
plain subcommand is one arm in `cli::parse` and one in `cli::dispatch`, as `anchan mcp` is.

Test it alone with `cargo test -p anchan`. The integration tests in `tests/anchan/` run the
built binary with `ANCHAN_DATA_DIR` and `ANCHAN_CONFIG_DIR` in temp dirs, and compare its
output with an in-process `Session` given the same input (`tests/anchan/support.rs`).
`tests/anchan/script.rs` holds the script workflows: a workflow is a list of `(id, params)`
steps passed to `check_workflow`. `tests/anchan/mcp.rs` drives `anchan mcp` as a subprocess with
`anchan_mcp::testing::spawn`. `tests/anchan/acceptance.rs` is the M1 exit check: over MCP tools
only it creates a palette, adds, adjusts (OKLCH) and renames colors, exports a `.gpl`, compares
it byte for byte with `tests/anchan/golden/acceptance.gpl`, re-imports it, and reads the palette
back from `anchan.json` in a second server. After an intended change to that output, regenerate
the golden file with `ANCHAN_BLESS=1 cargo test -p anchan --test anchan acceptance` and review
the diff; without `ANCHAN_BLESS` the test only compares. `tests/anchan/packaging.rs` checks `packaging/linux/`
against `anchan_core::app`. `tests/anchan/pick.rs` is the M2 exit check across real processes:
`anchan serve --screen`, a forwarded `anchan pick`, a commit through the control channel, then
the Fixture clipboard (`pick.paste`) and "Recent colors" in `anchan.json`. `tests/anchan/snap.rs` is the M3 exit check: a default Look made through `anchan run`,
`anchan serve --screen`, a forwarded `anchan snap --area`, annotations and `snap.copy` through
the control channel, the clipboard pasted back and compared with `snap.save`, and `anchan run`
exporting the same document as an `.anchan` file byte for byte equal to that save. The saved
image is compared with `tests/anchan/golden/snap-exit.png` (`ANCHAN_BLESS=1 cargo test -p anchan
--test anchan snap::` regenerates it).
`tests/anchan/launch.rs` checks there is never a second primary and that a dead one is
replaced. Both run every child through `support::Home`, which keeps it off the desktop.
