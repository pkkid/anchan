# Development

How to build, run and test Anchan, and how work moves through the project board.

## Prerequisites

- Rust stable, at the version pinned in `rust-toolchain.toml` (currently 1.100.0). With rustup
  the pin is picked up automatically. Without rustup (for example Fedora's packaged `rust` and
  `cargo`), install a toolchain of at least that version, plus `rustfmt` and `clippy`.
- Linux: GNOME on Wayland is the primary target. No C or C++ toolchain or system UI libraries
  are needed, because Anchan is pure Rust.
- `gh`, the GitHub CLI, for issues and pull requests.
- `cargo-nextest`, so the gate runs test binaries in parallel. It is a pure Rust dev tool
  installed on the machine, not a dependency:

  ```sh
  cargo install cargo-nextest --locked
  ```

  Without it the gate falls back to `cargo test`, prints a one-line hint, and runs the test
  binaries one after another.

## Workspace

The layout and layers are described in [architecture.md](architecture.md) §1. Each folder
under `crates/` is a library whose package is named `anchan-<folder>` (so `crates/core` is
`anchan-core`, which avoids a clash with Rust's own `core`). `apps/anchan` is the one binary.

Shared settings live at the workspace root:

- `Cargo.toml`: edition 2024, resolver 3, shared package metadata, `[workspace.dependencies]`
  and `[workspace.lints]`. Every crate sets `[lints] workspace = true`.
- `[workspace.lints]` denies `unwrap_used`, `expect_used`, `panic`, `todo` and
  `unimplemented`. `clippy.toml` allows unwrap, expect and panic inside tests only.
- Every crate starts with `#![forbid(unsafe_code)]`. The `platform-*` crates may relax this to
  `deny` when they need OS bindings.
- `rustfmt.toml`: formatting rules for `cargo fmt`.

## Build and run

```sh
cargo build --workspace
cargo run -p anchan -- --version
```

The dev profile builds third-party crates at `opt-level = 2` (`[profile.dev.package."*"]` in
the root `Cargo.toml`): unoptimized `png`, `tiny-skia` and `egui` made a `cargo run` Snap
drag take a large part of a second per frame. Our own crates stay at the dev default, quick
to rebuild and step through, except `anchan-ui-kit`: its snapshot rasterizer
(`testing::raster`) fills every pixel of every UI snapshot, and at `opt-level = 2` the UI
tests run about four times faster. A ui-kit edit rebuilds in about the same time either way
(about 5 s for ui-kit and ui tests). `anchan-render` is also at `opt-level = 2`: it draws every
Snap preview frame, and unoptimized a drag on a 2560x1440 capture spent about 45 ms of each
frame in it (5 ms optimized). `anchan-core` is too: its image code (PNG decode, crops) runs on
every eyedropper pick and capture, and a 3440x3360 desktop took about 0.45 s unoptimized
(0.04 s optimized). The first dev build after a clean takes a little longer.

To time a Snap drag frame (an edit plus the stage's preview) on a 2560x1440 capture:

```sh
cargo test -p anchan-engine --release --test engine snap_preview -- --nocapture
```

and the same drag through the real UI path, headless (canvas, commands, the stage's render and
texture upload, overlay) in a 1920x1080 window, drawing a rectangle and then moving it:

```sh
cargo test -p anchan-ui --release --test ui snap_perf -- --nocapture
```

A release run of either also checks it is under 16 ms.

A crash prints the usual panic report on stderr and appends it, with a backtrace, to
`crash.log` in the data dir (`~/.local/share/anchan/crash.log` on Linux), so a crash in a launch
from the desktop leaves something to read.

## Test

```sh
cargo nextest run --workspace   # everything, binaries in parallel (or cargo test --workspace)
cargo test -p anchan-color       # one crate on its own
```

Each crate's README names its own test command. Tests go in the lowest crate that fits.

Tests never touch the real user dirs. Take scratch dirs from `anchan_fs::testing::TempDir`, and
point the app at them with `anchan_fs::AppDirs::new` or, for a spawned binary, the
`ANCHAN_DATA_DIR` and `ANCHAN_CONFIG_DIR` environment variables.

### A headless primary: `anchan serve`

`anchan serve [--screen <png>]` is a running Anchan with no window, for tests of the launch and
forwarding path. It becomes primary through single instance, prints one ready line
(`{"ok": true, "result": {"serving": true, "pid": N}}`), then runs every request later
processes forward to it until one runs `app.quit`. An Anchan already running makes it fail with
exit code 2 (`an Anchan is already running`); a dead one is replaced. `--screen` gives it a
Fixture screen and clipboard; without it, it uses the desktop platform.

`ANCHAN_INSTANCE` picks the single-instance transport: `dbus` (the default on Linux, the
session bus name `io.github.pkkid.Anchan`) or `control` (the loopback control channel, token
file in the data dir). Tests set `ANCHAN_INSTANCE=control`, so they never take the real bus
name, and drive the primary with `anchan_control::Client` or with a second `anchan pick`:

```sh
export ANCHAN_DATA_DIR=$(mktemp -d) ANCHAN_CONFIG_DIR=$(mktemp -d) ANCHAN_INSTANCE=control
anchan serve --screen fixture.png &            # prints the ready line
anchan pick                                    # forwards pick.loupe.open, prints its envelope
anchan run app.about                           # a separate session; this does not forward
```

A test that runs `anchan pick` or `anchan serve` must also cut the child off from the desktop:
point `DBUS_SESSION_BUS_ADDRESS` at a socket that does not exist, unset `DISPLAY` and set
`WAYLAND_DISPLAY` to a name nobody serves (`Home::command` in `apps/anchan/tests/anchan/support.rs`
does all of this). A bare `anchan pick` on the developer's session opens the real loupe.

### UI tests and snapshots

UI is tested headless through `anchan_ui_kit::testing`; no test opens a window or needs a GPU.

- `TestUi::new(tokens, size, |ui| ...)` runs frames of any UI closure through `egui_kittest`
  with the tokens and bundled fonts applied. `get`, `has`, `click`, `type_text` and
  `press_key` find widgets by their accessible label (give an entry a label with
  `labelled_by`) and drive them, then run until the UI settles.
- `TestUi::render` draws the last frame on the CPU (`testing::raster`, on tiny-skia) over the
  tokens' window background.
- `assert_snapshot!("name", &image)` compares it with
  `tests/<crate folder>/snapshots/name.png` in the calling crate. A pixel counts as changed when
  a channel moves by more than 3, and up to 0.1% of pixels may change. On a mismatch the
  actual image is saved to `<temp dir>/anchan-snapshots/name.png` and the failure names it. A
  missing baseline fails.

To add or accept a baseline, run the test with `ANCHAN_UPDATE_SNAPSHOTS=1`, look at the new
PNG, and commit it. The PNG then shows up in the PR as a diff to review:

```sh
ANCHAN_UPDATE_SNAPSHOTS=1 cargo test -p anchan-ui-kit swatch_sheet
```

Widgets and tests take every color from `Tokens`; none writes one of its own.

### Adding an icon

The tool, layer and OSD icons are a subset of Material Symbols Rounded (Apache-2.0) in
`crates/ui-kit/assets/icons/MaterialSymbolsRounded-Subset.ttf`, pinned to weight 400, fill 0,
grade 0 and optical size 20. The subset holds only the glyphs named in
`crates/ui-kit/assets/icons/icons.txt`. To add one:

1. Find the symbol's name at https://fonts.google.com/icons and add it as a line to `icons.txt`.
2. Regenerate the subset. `scripts/icon-subset.py` is a dev tool, not a build step: it downloads
   the variable font at a pinned commit, instances and subsets it, and prints each name with its
   code point.

   ```sh
   uv run --with fonttools python scripts/icon-subset.py
   ```

3. Add a variant named by meaning to `Icon` in `crates/ui-kit/src/widgets/button.rs`, with its
   code point in `Icon::symbol` and in `Icon::ALL`.
4. Accept the `icons-dark` and `icons-light` baselines
   (`ANCHAN_UPDATE_SNAPSHOTS=1 cargo test -p anchan-ui-kit icons_match`). The test
   `every_font_icon_is_in_the_subset` fails if `icons.txt` and the enum disagree, or if the
   font grows past 100 KB.

### Render fingerprints

`render` output is checked against PNG baselines ("fingerprints") through the harness in
`crates/render/tests/render/support.rs`. `assert_fingerprint("name", &pixmap)` compares a
render with `crates/render/tests/render/fingerprints/name.png`:

- a pixel counts as changed when a channel moves by more than 4, and up to 0.2% of pixels may
  change (glyph antialiasing can move a step between platforms); sizes must match exactly;
- on a mismatch the actual image and a diff (changed pixels in red over a faded copy) are
  saved to `<temp dir>/anchan-fingerprints/name.png` and `name.diff.png`, and the failure names
  them. A missing baseline fails.

Fingerprints run in the Windows and macOS check too, since `anchan-render` is a core crate. To
add or accept one, run with `ANCHAN_UPDATE_FINGERPRINTS=1`, look at the PNG and commit it, so
the change is reviewed as an image diff in the PR:

```sh
ANCHAN_UPDATE_FINGERPRINTS=1 cargo test -p anchan-render
```

### Headless runs

Agents and tests stay off the live desktop (AGENTS.md rule 13). Most UI work never needs a
real window: the `ui-kit` harness above covers it. When the real app, a real Wayland client or
a real screenshot is needed, run it in a private GNOME session with `scripts/headless-run.sh`:

```sh
scripts/headless-run.sh --size 1280x800 --wait 3 --shot /tmp/anchan-shot.png -- cargo run -p anchan
```

It needs `dbus-run-session`, `mutter`, `pipewire`, `wireplumber`, `gst-launch-1.0` (with the
PipeWire plugin) and `python3-gobject`, all part of a Fedora GNOME install. Under a fresh
temporary `XDG_RUNTIME_DIR` it:

1. starts a private session bus with `dbus-run-session`, after removing the same live-session
   variables as the gate's test sandbox (below) plus `DBUS_SESSION_BUS_ADDRESS`, and points
   the XDG config, data, state and cache dirs at the same temporary folder (GSettings use the
   memory backend, and GVfs is off);
2. starts a private `pipewire` and `wireplumber`, then
   `mutter --headless --wayland --no-x11 --virtual-monitor WxH --wayland-display anchan-headless-<pid>`;
3. runs the command in its own process group with `WAYLAND_DISPLAY` set to that compositor;
4. after `--wait` seconds, with `--shot`, records the virtual monitor through mutter's
   `org.gnome.Mutter.ScreenCast` D-Bus API and saves one frame as a PNG with `gst-launch-1.0`;
5. stops the command's process group, mutter, WirePlumber and PipeWire (SIGTERM, then
   SIGKILL after two seconds), ends the bus and deletes the temporary folder. Stopping the
   script itself (Ctrl-C, `timeout`) tears the whole session down the same way.

`--monitor WxH` adds another virtual monitor beside the first (repeat it for more); `--shot`
records the first. The portal has no screenshot there, so to run the UI over a fixture screen
instead, set `ANCHAN_UI_SCREEN` to a PNG, and `ANCHAN_UI_MONITORS` to its layout when it shows
several monitors (`name,x,y,width,height` per monitor, separated by `;`, at scale 1). Mutter
names its virtual monitors `Meta-0`, `Meta-1` and so on:

```sh
ANCHAN_UI_SCREEN=desk.png ANCHAN_UI_MONITORS="Meta-0,0,0,1280,800;Meta-1,1280,0,600,900" \
  scripts/headless-run.sh --size 1280x800 --monitor 600x900 --wait 6 --shot /tmp/loupe.png \
  -- bash -c 'target/debug/anchan pick --mini & sleep 3; target/debug/anchan pick; wait'
```

The exit status is the command's own when it exits before `--wait` is up, so a failed build
or a missing binary is not reported as a pass. A command still running at that point is the
expected case and gives 0.

Nothing it starts can reach the live session: it has no address for the live compositor or
bus, and portals or other services the app wakes are activated on the private bus. Portals
that need GNOME Shell (Screenshot, the color picker, file dialogs) do not work there; test
those through the `platform-linux` fakes and list them as manual checks in the PR.

The compositor and helper logs go to `log` in the temporary runtime dir and are printed if
mutter or the screen cast fails to start. To do the same by hand, run the steps above in one
shell under `dbus-run-session`, and give the Wayland display a name of your own (never
`wayland-0`) so it cannot collide with the desktop or with another agent's run.

`scripts/headless-windows.sh` builds on it to check which windows the app maps (see
architecture.md). It runs a list of steps in one headless session: `anchan` invocations (the
first one logged with `WAYLAND_DEBUG=client`), `@sleep`, `@key`, `@close`, `@backdrop` and
`@expect A,B` (exactly the windows titled A and B have a buffer). Then it prints every
toplevel with its titles and when it was mapped and destroyed, and exits 1 when an `@expect`
failed. Build the app first; the script header lists the steps and options:

```sh
cargo build -p anchan
scripts/headless-windows.sh --shot /tmp/anchan-windows.png -- "pick --mini" "@sleep 2" "@expect Pick"
```

### The local gate

`cargo xtask ci` is the gate. Run it on this machine before every push (see architecture.md
§10). The `cargo xtask` alias lives in `.cargo/config.toml` and runs the `xtask` crate.

```sh
cargo xtask ci           # the full gate
cargo xtask ci --quick   # the same, but skips heavy tests and runs few property cases
cargo xtask ci --deep    # the same, with 1024 cases per property test
cargo xtask layers       # any single step: fmt, clippy, test, layers, deps, test-layout
```

The steps run in this order:

| Step | What it runs |
|---|---|
| `fmt` | `cargo fmt --all -- --check` |
| `clippy` | `cargo clippy --workspace --all-targets -- -D warnings` |
| `test` | `ANCHAN_FULL_TESTS=1 cargo nextest run --workspace --no-fail-fast --status-level fail --final-status-level slow --run-ignored all` (see below for `--quick`, `--deep` and the fallback) |
| `layers` | crates only depend on lower layers, and the toolkit and OS desktop rules (below) |
| `deps` | licences and the pure Rust rule, against `xtask/deps-allow.toml` (see below) |
| `test-layout` | tests are shaped as architecture.md §10 asks (see below) |

The `test` step runs every test binary at once with `cargo nextest run`, each test in its
own process. When `cargo nextest` is not installed it prints a hint and runs
`cargo test --workspace --lib --bins --tests --no-fail-fast -- --include-ignored` instead
(`ANCHAN_NO_NEXTEST=1` forces this fallback). The workspace has no doc-tests, and neither form
runs them; write examples as tests. The modes:

| Mode | Heavy tests | Variables | Cases per property test |
|---|---|---|---|
| `--quick` | skipped | none | 16 (unless the caller sets a variable) |
| default | run (`--run-ignored all`) | `ANCHAN_FULL_TESTS=1` | 256 |
| `--deep` | run | `ANCHAN_FULL_TESTS=1 ANCHAN_DEEP_TESTS=1` | 1024 |

Run the deep gate before a release, after a change to a fuzzed area (the engine contract
tests, the parsers, canvas geometry), or when a property test failed once and you want more
cases around it.

The test step cannot reach the live desktop (AGENTS.md rule 13). It runs its runner in a
scratch sandbox under the temp dir, removed afterwards; the runner and every test process it
starts inherit it:

- `WAYLAND_DISPLAY`, `WAYLAND_SOCKET`, `DISPLAY`, `XAUTHORITY`, `XDG_SESSION_TYPE`, the
  PipeWire and Pulse overrides and `AT_SPI_BUS_ADDRESS` are removed;
- `DBUS_SESSION_BUS_ADDRESS` points at a socket nobody listens on;
- `XDG_RUNTIME_DIR` (mode 700), `HOME` and the XDG config, data, cache and state dirs are fresh
  folders in the sandbox, with `CARGO_HOME` and `RUSTUP_HOME` pinned to their real folders;
- GLib keeps settings in memory and uses no GVfs (as `scripts/headless-run.sh` does).

The removed variables are `LIVE_VARS` in `xtask/src/ci.rs`; `scripts/headless-run.sh` removes
the same ones.

So a test that forgets to cut itself off finds no display, bus or portal. Tests that need a
bus or a compositor still start a private one. A plain `cargo test` outside the gate gets no
sandbox, so tests must still guard themselves; the gate is the backstop. The env builder is
`sandbox_env` in `xtask/src/ci.rs`.

Every step runs even when an earlier one fails, then a summary prints `PASS` or `FAIL` per
step with the reason, and the run exits non-zero if any step failed.

Heavy tests (slow builds, fuzz runs, screenshots) are marked
`#[ignore = "heavy: <why>"]`. A plain `cargo test` and `--quick` skip them; the full and deep
gates run them. Never mark a test heavy only to hide slowness: make it faster. The gate's own
tests in `xtask/src/ci.rs` are an example: they build two scratch workspaces, one with a
formatting error, a clippy warning and a failing test (each fails its own step) and one clean
but for a failing heavy test (the quick gate passes, the full gate fails only `test`).

`layers` reads `cargo metadata --no-deps` and checks every dependency a workspace crate
declares (normal, dev and build) against the table in `xtask/src/layers.rs`:

- a workspace dependency must sit in a strictly lower layer, so same-layer edges fail too;
- a workspace crate missing from the table fails, so register a new crate there;
- only `ui-kit` and `ui` may declare egui, eframe, winit or wgpu (or `egui_*`, `egui-*`,
  `wgpu-*`);
- only `platform-*` backends may declare ashpd, zbus, ksni, tray-icon, wayland-client, x11rb,
  windows, windows-sys, objc2 or `objc2-*`;
- `xtask` is tooling: it depends on no workspace crate and nothing depends on it.

A workspace holding none of the table's crates (such as the gate's scratch test workspaces)
is not an Anchan workspace and the step skips it.

`test-layout` reads the source (no build) and fails on:

- more than one integration test binary in a crate, or one not named `tests/<crate>.rs` (the
  crate's folder or package name). Further areas are modules in `tests/<crate>/`, pulled in
  with `#[path = "<crate>/<area>.rs"] mod <area>;`;
- a `.rs` file or folder named after a milestone (`parse_m1.rs`, `m2/`, `milestone_*`);
- a `proptest!` block without its own `#![proptest_config(..)]` setting a case count, or a
  `with_cases(..)` / `cases: ..` that is neither `anchan_core::testing::proptest_cases()`
  (maybe divided by a positive literal) nor a literal of at most 32.

`proptest_cases()` gives 16 cases, 256 when `ANCHAN_FULL_TESTS=1`, or 1024 when
`ANCHAN_DEEP_TESTS=1`. The full gate sets `ANCHAN_FULL_TESTS=1` for its test step, so every
push runs 256; `cargo xtask ci --deep` adds `ANCHAN_DEEP_TESTS=1`; `--quick` and a plain
`cargo test` leave both unset and stay fast. A test that runs one property per registered
command divides the count (the engine contract tests use `proptest_cases() / 8` per command,
and one case for a command with no params), since a whole-registry property test already
fuzzes every command at the full count.

Keep tests fast: the gate's test step should stay well under 12 s. Build expensive fixtures
once (a `LazyLock` clone of a base `Document`, hostile values made outside the loop), render
UI checks that do not compare a snapshot in a small window, and leave what a lower crate
already tests to that crate (a UI test asserts the command it sends and the toast, not the
file or clipboard the engine writes).

### Dependencies: `cargo xtask deps`

`deps` reads the resolved tree from `cargo metadata` (every target and platform, so Windows and
macOS deps are checked on Linux too). It needs no network once `Cargo.lock` exists and the
sources are fetched. It fails when:

- a crate is native: it has a `links` key, its name ends in `-sys`, or it build-depends on a C
  build tool (`cc`, `cmake`, `bindgen`, `pkg-config` and similar), unless a `[[native]]` entry
  allows it. An entry's `under` list names the workspace crates that may pull it in; for
  `windows-sys` and the `objc2` family that is the matching `platform-*` crate plus `ui` and
  `ui-kit`, which get them through eframe and winit. Under any other crate they still fail.
  An entry can pin features too: every `with-features` must be on and no `without-features`
  may be, for crates that only stay free of C with the right feature (`wayland-sys` needs
  `dlopen`, `wayland-backend` must not have `log`). The resolved features come from `cargo
  metadata`, unified over every target.
- a third-party crate's SPDX licence cannot be met from `[[licence]]` (MIT, Apache-2.0,
  BSD-2/3, ISC, Zlib, Unicode) or a per-crate `[[crate-licence]]` entry (MPL-2.0 goes there,
  after review; so does BSL-1.0 for `clipboard-win` and `error-code`, and IJG for
  `jpeg-encoder`). One allowed side of an `OR` is enough; both sides of an `AND` must be
  allowed. GPL, LGPL and AGPL can never be listed.

Every entry in `xtask/deps-allow.toml` needs a `reason`. Adding one is a reviewed change. A
`[[native]]` entry that matches nothing in the tree prints a note, so stale entries show up.
A workspace without the file allows nothing (the gate's own scratch workspaces rely on this).

A new check is a module in `xtask/src/` with `pub fn run(ctx: &Ctx) -> StepResult`, listed in
`STEPS` in `xtask/src/ci.rs` and in the help text in `xtask/src/main.rs`. `Ctx` runs cargo
for it (`ctx.cargo()`, `ctx.metadata(..)`), and its tests share the scratch folders in
`xtask/src/testing.rs`.

### GitHub Actions

`.github/workflows/portability.yml` is the only workflow. It catches Windows and macOS breaks
and nothing else; anything that can run locally stays local, so never add fmt, clippy, xtask
checks or heavy tests there.

- Pull requests into `main` run **Windows only**. macOS runners often queue for 10 to 25
  minutes, so macOS runs after the merge (pushes to `main`) and on demand: `gh workflow run
  portability.yml --ref <branch>` checks macOS on a branch before merging. A newer push
  cancels the older run on the same PR or branch.
- Skips changes that only touch `docs/`, `mockups/`, `notes/`, Markdown files or licenses.
- Steps: toolchain from `rust-toolchain.toml`, cache, `cargo test` for the headless core
  crates, then `cargo check` (no build) of `anchan`, `anchan-ui` and `anchan-ui-kit`, which
  catches compile breaks in the app and UI without paying for egui and wgpu codegen.
- The cache is shared per OS and saved only by runs on `main`, so every PR starts from main's
  warm build. Debug info is off (`CARGO_PROFILE_*_DEBUG=0`) to keep builds and caches small.
- The headless core crates are every crate except `anchan-ui`, `anchan-ui-kit`, the `anchan` app
  (type-checked only; its CLI tests run locally) and the `platform-*` backends for other OSes.
  The list is `CORE_CRATES` at the top of the workflow, and the job adds its own backend
  (`anchan-platform-windows` or `anchan-platform-macos`). When you add a headless crate, add it
  to `CORE_CRATES`.
- Target: a PR's check finishes in 2 to 3 minutes. If it gets slower, fix the cause (cache
  misses, a new heavy dependency in a core crate) rather than adding runners.

## Tasks and the project board

Work is tracked as GitHub issues in `pkkid/anchan` on the project board
<https://github.com/users/pkkid/projects/6>, with one GitHub milestone per plan milestone in
[plan.md](plan.md). Each milestone has a parent issue (for example "M0: Decide and scaffold")
and its stories are sub-issues of it.

An issue moves across the board's Status column as work happens:

1. **Todo**: filed, with a goal, a scope and a "Done when" list.
2. **In Progress**: someone has picked it up and created a branch for it.
3. **Done**: its pull request is merged and every "Done when" line is met. Close the issue.

File new work and backlog items as issues there rather than in docs or code comments.
