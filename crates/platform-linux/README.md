# anchan-platform-linux

Linux backend for `anchan-platform`: xdg-desktop-portal services via ashpd, the X11 clipboard,
the upload launcher, single instance over D-Bus, and Wayland window effects and monitor layout.

| Module | What it holds |
|---|---|
| `clipboard` | `LinuxClipboard` (the `Clipboard` trait over a `Selection` seam), `X11Selection` (the real seam) and the format conversion between them. |
| `portal` | Shared portal plumbing: the session bus connection, `block_on`, `Parent` window handles, `Failure` and its error codes, and the `PortalBackend` seam with `DesktopPortal`, the real one. |
| `screenshot` | `PortalScreen` (`ScreenSource` on the Screenshot portal) and the capped read of the file it saves. |
| `pick_color` | `PortalSampler` (`ColorSampler` on the PickColor portal). |
| `settings` | `PortalAppearance` (`Appearance` on the Settings portal), cached and kept current by the change signal over a `SettingsBackend` seam, with `DesktopSettings`, the real one. |
| `file_chooser` | `PortalFileChooser` (`FileChooser` on the FileChooser portal) over a `FileChooserBackend` seam, with `DesktopFileChooser`, the real one. |
| `launcher` | `LinuxLauncher` (`Launcher`): `run`, the upload command through `/bin/sh` with a timeout and output cap, and "Open with..." over the `Opener` seam, with `DesktopOpener` (the OpenURI portal) the real one. |
| `monitors` | `WaylandMonitors` (`Monitors`, Linux only): the monitor layout from `xdg-output`, on a short connection of its own to `WAYLAND_DISPLAY` (never `WAYLAND_SOCKET`, which is winit's). Logical position and size come from `xdg_output`, the physical size from the output's current mode, so the scale is exact under fractional scaling. `layout_of` turns what was heard into a `MonitorLayout` and is the tested part; off Wayland or without `xdg-output` it is `unsupported`. |
| `effects` | `WaylandEffects` (`WindowEffects`, Linux only): the ruler's blur through `ext-background-effect-v1`, bound on the window's own `wl_display` (winit's) with a separate event queue, the surface taken from the window's borrowed Wayland handle. An effect whose surface is gone is only destroyed, since a blur region on a destroyed surface is a protocol error. The crate is `deny(unsafe_code)` for its two scoped `allow`s here. |
| `instance` | `DbusInstance` (`Instance` on the session bus name `io.github.pkkid.Anchan`) and the checks the primary runs on every forwarded call. |

A private `uri` module holds the `file://` URI decoding that the clipboard, Screenshot and
FileChooser share.

`anchan_platform_linux::platform()` builds the Linux `Platform`: the portals (Screenshot,
PickColor, Settings, FileChooser), the X11 clipboard, the launcher, single instance over D-Bus,
and the Wayland window effects and monitor layout, with `Fixture` services for what is not
built yet (shortcuts, tray, notifier). Building it touches no desktop; each service connects
when first called.

## Portals

Portal services talk to xdg-desktop-portal through `ashpd` 0.13 on `zbus` 5 with zbus's own
`async-io` executor: pure Rust, no tokio, and the same zbus AccessKit already brings in. Every
call goes through the `PortalBackend` seam, so the call Anchan builds and the way it handles the
answer are tested with a fake portal and no bus (`tests/platform-linux/screenshot.rs` and
`pick_color.rs`). Only the `Desktop*` backends talk to the portals.

- **Connection.** One session bus connection per process (`portal::connection`), opened on the
  first call. A failed open is not kept, so a later call tries again.
- **Blocking.** `portal::block_on` runs one call to its end on the calling thread. An
  interactive call waits for the user.
- **Parent window.** `Parent::X11(xid)` or `Parent::Wayland(handle)` (an `xdg-foreign` export),
  parsed from and printed as the portal's `x11:<hex>` / `wayland:<handle>` form. Set with
  `set_parent`; without one the dialog stands alone.
- **Errors.** A dismissed dialog (response 1) is `cancelled`. A refusal (response 2,
  `NotAllowed`, `AccessDenied`) is `permission_denied`. No session bus, no portal frontend or
  no backend for the interface (`ServiceUnknown`, `UnknownInterface`, `UnknownMethod`, ...) is
  `unsupported`. Anything else on the bus is `io`.

### Screenshot

- `Screen` asks for a non-interactive capture of every monitor (one image of the whole
  desktop; `WaylandMonitors` says which pixels are which monitor). `Area` and `Window` ask for
  an interactive one: GNOME shows its own screenshot UI and the user picks the area or window
  there; Anchan cannot preselect which. With a window, Anchan's area capture uses its own
  selector over a `Screen` capture instead, so `Area` is only asked without one (`anchan run`,
  MCP).
- `pointer` is carried in `ScreenshotCall`, but the portal has no option for it, so
  `DesktopPortal` drops it. GNOME's interactive UI has its own pointer toggle.
- The portal answers a `file://` URI. Anchan decodes `%XX` escapes, refuses any other URI with
  `io`, and reads the file with `anchan_fs::read_limited` capped at `MAX_FILE_BYTES` (a
  `MAX_PIXELS` image stored raw, plus 1 MiB). A larger file is `bad_params` after reading at
  most one byte past the cap. A file that is not a PNG is `io`.
- The portal does not report the screen's scale, so a screenshot carries the scale set with
  `PortalScreen::set_scale`, 1 until set. `platform()` hands the screen source out boxed and
  nothing sets it yet, so the app's screenshots carry 1; per-monitor scales come from
  `WaylandMonitors`.
- The saved file is left where the portal put it (see the parent issue's open question 3).

### PickColor

GNOME shows its own crosshair. The answer is sRGB floats; values a hair outside `0..=1` are
clamped, a NaN or infinity is `io`. The color is opaque.

### Settings (appearance)

`PortalAppearance` reads `color-scheme` and `accent-color` in `org.freedesktop.appearance`.
The UI asks every frame, so the bus is only used once:

- **First call.** Subscribes to `SettingChanged` (on an `anchan-settings` thread), then reads
  both keys. Every later call answers from the cache.
- **Changes.** The signal updates the cache from its thread; the UI sees the new value on its
  next call. A key the signal reports while the first read is under way keeps the signalled
  value, which is the newer one.
- **Scheme.** 1 is `Dark`, 2 is `Light`; 0, any other value or an unset key is
  `NoPreference` (Adwaita then uses light).
- **Accent.** sRGB floats as an opaque color. The portal says a value outside `0..=1` means
  no accent (GNOME sends `(-1, -1, -1)`); that, a NaN and an unset key are `None`, which
  leaves the UI on its token default.
- **Errors.** The usual portal mapping (no portal is `unsupported`). A failed first call is
  kept for `RETRY_AFTER` (10 s) so a desktop without the portal is not asked every frame;
  a watch that started is not started again on a retry.

### FileChooser

GNOME shows its own dialog; Anchan asks for one local file.

- `open` sends `OpenFile` (one file, no folders); `save` sends `SaveFile` with the suggested
  name as `current_name`. Open drops the suggested name.
- The filters go as glob filters, the first one selected. A filter with no patterns, or a
  suggested name that is empty or holds a `/`, is `bad_params` before the portal is asked.
- An empty title becomes `Open File` or `Save File`. With a parent window the dialog is modal
  to it.
- The answer is a `file://` URI, decoded like a screenshot's. A dismissed dialog, or an
  answer with no file, is `cancelled`; a URI that is not a local file is `io`.

`tests/platform-linux/settings.rs` and `file_chooser.rs` test both with fake backends. Two
tests also check that `platform()` serves these services: each runs a check in a child test
process whose `DBUS_SESSION_BUS_ADDRESS` leads nowhere (helpers in
`tests/platform-linux/common.rs`), where a real portal service answers `unsupported` (a
fixture would answer). No dialog can open there. The child halves do nothing unless that dead
address is set, so `--include-ignored` or a filtered run never reaches the live session.

## Single instance

`DbusInstance` makes Anchan single-instance by owning `io.github.pkkid.Anchan` on the session
bus.

- **Acquire.** Open a session bus connection of its own with the object at
  `/io/github/pkkid/Anchan` already served on it, then request the name with `DoNotQueue`.
  Getting it (or already owning it) is `Primary`. Finding it taken (zbus answers `NameTaken`)
  is `Secondary`, and the object is taken down again. No session bus is `unsupported`, so the
  caller can fall back to the control channel.
- **Forward.** A secondary calls `io.github.pkkid.Anchan.Run(s id, s params_json) -> s` on the
  name and returns the envelope text it answers. It checks the params first, so bad ones fail
  with `bad_params` without a round trip. No answer within 35 seconds, or a primary that is
  gone, is `io`.
- **Serve.** `Run` hands the call to the session as an `Incoming` (`take_requests` or
  `next_request`) and waits up to 30 seconds for its answer, off the bus executor so other
  calls and portal replies keep flowing. An unanswered or dropped request answers an `io`
  envelope.
- **Hostile input.** An empty id or one over 256 bytes, params over 16 MiB, params that are not
  JSON (including JSON nested past serde_json's depth limit) and JSON that is not an object get
  a `bad_params` envelope and never reach the session. At most 16 calls wait at once, and at
  most 16 requests sit queued for the session; more get an `io` envelope at once. A request
  whose caller has already timed out is dropped instead of handed to the session. Wrong D-Bus
  argument types or an unknown method are refused by zbus with a D-Bus error. The primary
  keeps serving after any of these.
- **Envelopes.** This crate sits below the engine, so the primary's own error envelopes are
  built from `anchan_core::Error` in the engine's shape (`{"ok": false, "error": {code,
  message}}`).
- **Release.** Dropping a primary `DbusInstance` releases the name and closes its connection.
- **Why its own connection.** zbus starts an object server added to a built connection on its
  executor, and a call that arrives before it has started is dropped unanswered (seen about
  once in 1500 fresh peer-to-peer links). An object served on the connection builder
  (`serve_at`) is running before the connection is handed back, so the instance builds its own
  connection that way instead of adding the object to the shared portal connection.

The object and the client run over any zbus connection. `tests/platform-linux/instance.rs`
runs them over a peer-to-peer link on a Unix socket pair (`DbusInstance::peer_primary`, which
takes the link's connection builder, and `peer_secondary`), so no bus daemon is needed and no
name is taken. No test reaches the session bus. Owning the name on a real session bus is a
manual check.

## Clipboard

`LinuxClipboard<S: Selection>` turns `ClipboardData` into named formats and back. The
`Selection` seam only moves formats and bytes, so conversion, size caps and error codes are
tested with a fake selection and no display (`tests/platform-linux/clipboard.rs`).
`X11Clipboard` is `LinuxClipboard<X11Selection>`, the real one.

- **Write.** Text is offered as `UTF8_STRING` and `text/plain;charset=utf-8`, plus `text/plain`
  and `STRING` when it is ASCII. An image is offered as `image/png`. `Files` are offered as
  `x-special/gnome-copied-files` (`copy`, then one `file://` URI per line, what Nautilus
  pastes), `text/uri-list` (CRLF lines) and their paths as UTF-8 text, one per line. Paths must
  be absolute; no files or a relative path is `bad_params`. URIs escape every byte outside
  `A-Z a-z 0-9 / - . _ ~` as `%XX`.
- **Read.** Files when `x-special/gnome-copied-files` is on offer, or `text/uri-list` with no
  text beside it; else an image when `image/png` is on offer; else text (UTF-8 names first,
  then `text/plain`, then Latin-1 `STRING`). A copied link (`text/uri-list` with text) reads as
  text. Only local files are kept (`file:///p` and `file://localhost/p`, `%XX` decoded);
  comments, remote URIs (`sftp://`, `smb://`) and broken escapes are skipped, and a file copy
  with no local file reads as `None`.
- **Caps.** At most `MAX_BYTES` (a `MAX_PIXELS` image stored raw, plus 1 MiB) is read; the size
  is checked before the data is fetched. A PNG over `MAX_PIXELS`, a broken PNG or data that is
  not a PNG fail with `io`.
- **Errors.** No display to reach (no `$DISPLAY`, no socket, the server refused Anchan) is
  `unsupported`. A connection that breaks or an owner that does not answer within 5 seconds is
  `io`. An owner that refuses a format reads as `None`. Nothing panics.

### Why X11, and why not `arboard`

GNOME on Wayland gives the clipboard only to the focused window, and offers no data-control
protocol. Xwayland clients can always use it, and Mutter bridges the X11 `CLIPBOARD` selection
to Wayland apps both ways. So `X11Selection` speaks the ICCCM selection protocol to Xwayland,
with `INCR` for large data and BIG-REQUESTS so that most images go in one request.

`arboard` and `x11rb` both depend on `rustix`, which pulls in `linux-raw-sys` and, for Windows
targets, `windows-sys`. `cargo xtask deps` rejects both here without new allow entries.
`X11Selection` uses a plain `std` Unix socket and `x11rb-protocol` (pure Rust, MIT or
Apache-2.0, no native code) for the wire format only, so it needs no allow entry.

Each `formats` or `fetch` call opens its own connection. A `write` takes the selection and
hands it to a background thread (`anchan-clipboard`) that answers pastes until another app takes
the clipboard or Anchan exits.

### When Anchan exits

The X11 selection dies with its owner, but Mutter's clipboard manager copies the clipboard as
soon as an app sets it and serves that copy once the owner is gone. Checked on GNOME Shell 51:
text and `image/png` (up to a 40 MB test payload) still paste after Anchan exits. So in
on-demand mode a picked color stays on the clipboard and Anchan does not need to stay alive.
Other desktops without a clipboard manager lose the contents when Anchan exits.

Mutter stalls a Wayland paste when an `INCR` chunk arrives while that paste is waiting for data
(it drops the pending read). With BIG-REQUESTS, Anchan uses `INCR` only for data over about
16 MB, so only a Wayland paste of something that large can still stall while Anchan owns the
clipboard. Mutter's own copy reads every size correctly, and Anchan reads `INCR` from Mutter.

## Launcher

- **Upload command.** `run(cmdline, file, timeout, max_output)` runs `/bin/sh -c cmdline anchan
  file` with `ANCHAN_FILE` set, standard input from `/dev/null`, and the shell leading its own
  process group. Standard output comes back as UTF-8 (bad bytes become U+FFFD). A non-zero
  exit or a signal is `io` with up to `MAX_STDERR` (4 KiB) of standard error; the rest is
  drained so a chatty command never blocks. Past the timeout, or once it prints more than the
  cap, the whole group is killed (`/bin/sh`'s `kill` builtin with `-<pgid>`, since the crate
  keeps `unsafe` to `effects` and so has no `libc`) and the call is `io`. A background job that keeps
  standard output open counts as still running; one that keeps only standard error open does
  not delay the answer (at most 200 ms) and its group is killed. A job that closes or
  redirects both streams is left running. An empty command line is `bad_params`.
  `LinuxLauncher` uses `RUN_TIMEOUT` and `MAX_RUN_OUTPUT` unless built `with_limits`.
- **Open with.** The file must exist (else `io`). `DesktopOpener` opens it and passes the file
  descriptor to OpenURI's `OpenFile` with `ask` set, so GNOME always shows its app chooser over
  the window set with `set_parent`. Errors map like every portal: dismissed is `cancelled`,
  refused `permission_denied`, no portal `unsupported`, anything else `io`. The tests use a
  fake `Opener` (`tests/platform-linux/launcher.rs`) and run only scripted `sh` commands.

Test it alone with `cargo test -p anchan-platform-linux`. No display, session bus or bus daemon
is needed.
