# shade-platform-linux

Linux backend: portals via ashpd, clipboard and the StatusNotifierItem tray.

| Module | What it holds |
|---|---|
| `clipboard` | `LinuxClipboard` (the `Clipboard` trait over a `Selection` seam), `X11Selection` (the real seam) and the format conversion between them. |
| `portal` | Shared portal plumbing: the session bus connection, `block_on`, `Parent` window handles, `Failure` and its error codes, and the `PortalBackend` seam with `DesktopPortal`, the real one. |
| `screenshot` | `PortalScreen` (`ScreenSource` on the Screenshot portal) and the capped read of the file it saves. |
| `pick_color` | `PortalSampler` (`ColorSampler` on the PickColor portal). |

`shade_platform_linux::platform()` builds the Linux `Platform`: the portals and the X11
clipboard, with `Fixture` services for what is not built yet (shortcuts, tray, notifier,
appearance, file chooser, single instance). Building it touches no desktop; each service
connects when first called.

## Portals

Portal services talk to xdg-desktop-portal through `ashpd` 0.13 on `zbus` 5 with zbus's own
`async-io` executor: pure Rust, no tokio, and the same zbus AccessKit already brings in. Every
call goes through the `PortalBackend` seam, so the call Shade builds and the way it handles the
answer are tested with a fake portal and no bus (`tests/platform-linux/screenshot.rs` and
`pick_color.rs`). `DesktopPortal` is the only code that touches D-Bus.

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

- `Screen` asks for a non-interactive capture of every monitor. `Area` and `Window` ask for an
  interactive one: GNOME shows its own screenshot UI and the user picks the area or window
  there; Shade cannot preselect which.
- `pointer` is carried in `ScreenshotCall`, but the portal has no option for it, so
  `DesktopPortal` drops it. GNOME's interactive UI has its own pointer toggle.
- The portal answers a `file://` URI. Shade decodes `%XX` escapes, refuses any other URI with
  `io`, and reads the file with `shade_fs::read_limited` capped at `MAX_FILE_BYTES` (a
  `MAX_PIXELS` image stored raw, plus 1 MiB). A larger file is `bad_params` after reading at
  most one byte past the cap. A file that is not a PNG is `io`.
- The portal does not report the screen's scale, so a screenshot carries the scale set with
  `PortalScreen::set_scale` (1 until set; the UI knows its monitor's scale).
- The saved file is left where the portal put it (see the parent issue's open question 3).

### PickColor

GNOME shows its own crosshair. The answer is sRGB floats; values a hair outside `0..=1` are
clamped, a NaN or infinity is `io`. The color is opaque.

## Clipboard

`LinuxClipboard<S: Selection>` turns `ClipboardData` into named formats and back. The
`Selection` seam only moves formats and bytes, so conversion, size caps and error codes are
tested with a fake selection and no display (`tests/platform-linux/clipboard.rs`).
`X11Clipboard` is `LinuxClipboard<X11Selection>`, the real one.

- **Write.** Text is offered as `UTF8_STRING` and `text/plain;charset=utf-8`, plus `text/plain`
  and `STRING` when it is ASCII. An image is offered as `image/png`. `Files` answers
  `unsupported` until M3.3.
- **Read.** An image when `image/png` is on offer, else text (UTF-8 names first, then
  `text/plain`, then Latin-1 `STRING`). A GNOME file manager copy
  (`x-special/gnome-copied-files` on offer) reads as `None` until M3.3 reads `Files`; a copied
  link (`text/uri-list` with text) reads as text.
- **Caps.** At most `MAX_BYTES` (a `MAX_PIXELS` image stored raw, plus 1 MiB) is read; the size
  is checked before the data is fetched. A PNG over `MAX_PIXELS`, a broken PNG or data that is
  not a PNG fail with `io`.
- **Errors.** No display to reach (no `$DISPLAY`, no socket, the server refused Shade) is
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
hands it to a background thread (`shade-clipboard`) that answers pastes until another app takes
the clipboard or Shade exits.

### When Shade exits

The X11 selection dies with its owner, but Mutter's clipboard manager copies the clipboard as
soon as an app sets it and serves that copy once the owner is gone. Checked on GNOME Shell 51:
text and `image/png` (up to a 40 MB test payload) still paste after Shade exits. So in
on-demand mode a picked color stays on the clipboard and Shade does not need to stay alive.
Other desktops without a clipboard manager lose the contents when Shade exits.

Mutter stalls a Wayland paste when an `INCR` chunk arrives while that paste is waiting for data
(it drops the pending read). With BIG-REQUESTS, Shade uses `INCR` only for data over about
16 MB, so only a Wayland paste of something that large can still stall while Shade owns the
clipboard. Mutter's own copy reads every size correctly, and Shade reads `INCR` from Mutter.

Test it alone with `cargo test -p shade-platform-linux`. No display or session bus is needed.
