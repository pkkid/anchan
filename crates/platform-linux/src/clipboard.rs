//! The Linux clipboard: text, images and files through the X11 `CLIPBOARD` selection.
//!
//! [`LinuxClipboard`] implements [`Clipboard`] over a [`Selection`], the small seam that moves
//! named formats and their bytes. Everything between Shade's [`ClipboardData`] and those bytes
//! (which format to read, PNG encoding and decoding, size caps, error codes) lives here and is
//! tested with a fake selection, no display needed.
//!
//! [`X11Selection`] is the real seam. It speaks the X11 selection protocol (ICCCM, with `INCR`
//! for large data) to Xwayland, which GNOME bridges to the Wayland clipboard both ways. It
//! talks over a plain Unix socket and uses `x11rb-protocol` only for the wire format, so it
//! pulls in no native code (README.md has why not `arboard` or `x11rb`).
//!
//! A write hands the data to a background thread that owns the selection and answers paste
//! requests until another app takes the clipboard or Shade exits.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use shade_core::{Error, ErrorCode};
use shade_platform::image::MAX_PIXELS;
use shade_platform::{Clipboard, ClipboardData, RgbaImage};

#[cfg(unix)]
pub use x11::X11Selection;

/// The most bytes Shade takes from another app's clipboard: a [`MAX_PIXELS`] image stored raw,
/// plus room for PNG overhead. More fails with `io` before it is all read.
pub const MAX_BYTES: usize = (MAX_PIXELS * 4 + (1 << 20)) as usize;

/// Format names Shade reads and writes. X11 calls them targets; most are MIME types.
pub mod format {
    /// A PNG image.
    pub const PNG: &str = "image/png";
    /// UTF-8 text, the X11 name.
    pub const UTF8_STRING: &str = "UTF8_STRING";
    /// UTF-8 text, the MIME name.
    pub const TEXT_UTF8: &str = "text/plain;charset=utf-8";
    /// Text in an unnamed charset; Shade offers it only for ASCII.
    pub const TEXT_PLAIN: &str = "text/plain";
    /// Latin-1 text, the X11 name; Shade offers it only for ASCII.
    pub const STRING: &str = "STRING";
    /// Files copied in a GNOME file manager: `copy` or `cut`, then one `file://` URI per line.
    pub const GNOME_FILES: &str = "x-special/gnome-copied-files";
    /// A list of URIs (RFC 2483), one per line, the format most apps paste files from.
    pub const URI_LIST: &str = "text/uri-list";

    /// Every format [`super::LinuxClipboard::read`] looks for.
    pub const KNOWN: [&str; 7] = [
        PNG,
        UTF8_STRING,
        TEXT_UTF8,
        TEXT_PLAIN,
        STRING,
        GNOME_FILES,
        URI_LIST,
    ];
}

/// One format on offer and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The format name, such as [`format::PNG`].
    pub format: String,
    /// The bytes a paste in that format receives.
    pub bytes: Arc<[u8]>,
}

impl Offer {
    /// An offer of `bytes` as `format`.
    pub fn new(format: impl Into<String>, bytes: impl Into<Arc<[u8]>>) -> Offer {
        Offer {
            format: format.into(),
            bytes: bytes.into(),
        }
    }
}

/// The seam under [`LinuxClipboard`]: the system selection as named formats and bytes.
///
/// Backends fail with `unsupported` when there is no clipboard to reach (no display) and `io`
/// when talking to it breaks. An owner that refuses a format is not an error.
pub trait Selection: Send {
    /// The formats the clipboard holds now, by name. Empty when nothing owns it.
    fn formats(&mut self) -> Result<Vec<String>, Error>;
    /// The clipboard contents in `format`, or `None` when the owner refuses or has gone.
    /// Data over `limit` bytes fails with `io` without being read in full.
    fn fetch(&mut self, format: &str, limit: usize) -> Result<Option<Vec<u8>>, Error>;
    /// Takes the clipboard, offering each format with its bytes.
    fn offer(&mut self, offers: Vec<Offer>) -> Result<(), Error>;
}

/// [`Clipboard`] for Linux over any [`Selection`].
///
/// - `write`: text is offered as UTF-8 (`UTF8_STRING`, `text/plain;charset=utf-8`, plus
///   `text/plain` and `STRING` when it is ASCII); an image as `image/png`; files as
///   `x-special/gnome-copied-files` and `text/uri-list`, with their paths as text.
/// - `read`: files when a GNOME file manager copy is on offer, or a `text/uri-list` with no
///   text beside it; else an image when `image/png` is on offer; else text. Only local
///   (`file://`) files are kept; a copy with none reads as `None`. Data over [`MAX_BYTES`], a
///   broken PNG or an image over [`MAX_PIXELS`] fail with `io`.
#[derive(Debug)]
pub struct LinuxClipboard<S> {
    selection: S,
}

/// The real Linux clipboard: [`LinuxClipboard`] over [`X11Selection`].
#[cfg(unix)]
pub type X11Clipboard = LinuxClipboard<X11Selection>;

#[cfg(unix)]
impl LinuxClipboard<X11Selection> {
    /// The clipboard of the X11 display in `$DISPLAY` (Xwayland on GNOME).
    pub fn new() -> X11Clipboard {
        LinuxClipboard::with_selection(X11Selection::new())
    }
}

#[cfg(unix)]
impl Default for LinuxClipboard<X11Selection> {
    fn default() -> Self {
        LinuxClipboard::new()
    }
}

impl<S: Selection> LinuxClipboard<S> {
    /// A clipboard over the given selection.
    pub fn with_selection(selection: S) -> LinuxClipboard<S> {
        LinuxClipboard { selection }
    }

    /// The selection underneath.
    pub fn selection(&self) -> &S {
        &self.selection
    }

    /// The selection underneath, mutably.
    pub fn selection_mut(&mut self) -> &mut S {
        &mut self.selection
    }
}

impl<S: Selection> Clipboard for LinuxClipboard<S> {
    fn read(&mut self) -> Result<Option<ClipboardData>, Error> {
        let formats = self.selection.formats()?;
        let Some(format) = choose(&formats) else {
            return Ok(None);
        };
        let Some(bytes) = self.selection.fetch(format, MAX_BYTES)? else {
            return Ok(None);
        };
        if bytes.len() > MAX_BYTES {
            return Err(too_big());
        }
        match decode(format, &bytes)? {
            // A file copy of only remote files holds nothing Shade reads.
            ClipboardData::Files(files) if files.is_empty() => Ok(None),
            data => Ok(Some(data)),
        }
    }

    fn write(&mut self, data: ClipboardData) -> Result<(), Error> {
        let offers = encode(&data)?;
        self.selection.offer(offers)
    }
}

/// The format [`LinuxClipboard::read`] takes from `formats`, or `None` when it reads none.
pub fn choose(formats: &[String]) -> Option<&'static str> {
    let has = |f: &str| formats.iter().any(|g| g == f);
    const TEXT: [&str; 4] = [
        format::UTF8_STRING,
        format::TEXT_UTF8,
        format::TEXT_PLAIN,
        format::STRING,
    ];
    if has(format::GNOME_FILES) {
        return Some(format::GNOME_FILES);
    }
    // Browsers offer `text/uri-list` next to plain text for a copied link, which is text. A
    // list on its own (or with only an image) is a file copy.
    if has(format::URI_LIST) && !TEXT.iter().any(|f| has(f)) {
        return Some(format::URI_LIST);
    }
    std::iter::once(format::PNG).chain(TEXT).find(|f| has(f))
}

/// What [`LinuxClipboard::write`] offers for `data`.
pub fn encode(data: &ClipboardData) -> Result<Vec<Offer>, Error> {
    match data {
        ClipboardData::Text(text) => {
            let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
            let mut names = vec![format::UTF8_STRING, format::TEXT_UTF8];
            if text.is_ascii() {
                names.extend([format::TEXT_PLAIN, format::STRING]);
            }
            Ok(names
                .into_iter()
                .map(|f| Offer::new(f, Arc::clone(&bytes)))
                .collect())
        }
        ClipboardData::Image(image) => Ok(vec![Offer::new(format::PNG, image.to_png()?)]),
        ClipboardData::Files(paths) => {
            if paths.is_empty() {
                return Err(Error::bad_params("there are no files to copy"));
            }
            let uris = paths
                .iter()
                .map(|p| file_uri(p))
                .collect::<Result<Vec<_>, _>>()?;
            let gnome = format!("copy\n{}", uris.join("\n"));
            // RFC 2483 ends every line with CRLF.
            let list: String = uris.iter().map(|u| format!("{u}\r\n")).collect();
            let text = paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n");
            let text: Arc<[u8]> = Arc::from(text.as_bytes());
            Ok(vec![
                Offer::new(format::GNOME_FILES, gnome.into_bytes()),
                Offer::new(format::URI_LIST, list.into_bytes()),
                Offer::new(format::UTF8_STRING, Arc::clone(&text)),
                Offer::new(format::TEXT_UTF8, text),
            ])
        }
    }
}

/// The `file://` URI of an absolute local path, with every byte outside the URI's unreserved
/// set and `/` written as `%XX`. A relative path is `bad_params`.
pub fn file_uri(path: &Path) -> Result<String, Error> {
    if !path.is_absolute() {
        return Err(Error::bad_params(format!(
            "{} is not an absolute path, so it cannot go on the clipboard",
            path.display()
        )));
    }
    let mut uri = String::from("file://");
    for &b in path_bytes(path).iter() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(uri)
}

/// The local files in a list of URIs, one per line, in either clipboard file format. Blank
/// lines, `#` comments (RFC 2483) and a GNOME `copy` or `cut` line are skipped, and so is any
/// URI that is not a local file (`sftp://`, `smb://`, ...) or does not decode.
pub fn files_of(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && *l != "copy" && *l != "cut")
        .filter_map(local_path)
        .collect()
}

/// The local path of a `file://` URI (`file:///p` or `file://localhost/p`), `%XX` decoded.
fn local_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut out = Vec::with_capacity(rest.len());
    let mut it = rest.bytes();
    while let Some(b) = it.next() {
        if b == b'%' {
            let hi = char::from(it.next()?).to_digit(16)?;
            let lo = char::from(it.next()?).to_digit(16)?;
            out.push(u8::try_from(hi << 4 | lo).ok()?);
        } else {
            out.push(b);
        }
    }
    // A NUL cannot be in a path.
    if out.contains(&0) {
        return None;
    }
    Some(path_from_bytes(out))
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

/// Turns clipboard bytes in `format` back into [`ClipboardData`]. A file copy keeps only its
/// local files, so it can come back as an empty `Files`.
pub fn decode(format: &str, bytes: &[u8]) -> Result<ClipboardData, Error> {
    match format {
        format::GNOME_FILES | format::URI_LIST => Ok(ClipboardData::Files(files_of(
            &String::from_utf8_lossy(bytes),
        ))),
        format::PNG => RgbaImage::from_png(bytes)
            .map(ClipboardData::Image)
            .map_err(|e| io(format!("the clipboard image is unreadable: {}", e.message))),
        format::STRING => Ok(ClipboardData::Text(latin1(bytes))),
        format::TEXT_PLAIN => Ok(ClipboardData::Text(match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => latin1(bytes),
        })),
        format::UTF8_STRING | format::TEXT_UTF8 => Ok(ClipboardData::Text(
            String::from_utf8_lossy(bytes).into_owned(),
        )),
        other => Err(Error::new(
            ErrorCode::Unsupported,
            format!("Shade does not read `{other}` from the clipboard"),
        )),
    }
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn io(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Io, message)
}

fn too_big() -> Error {
    io(format!(
        "the clipboard holds more than the {MAX_BYTES} byte limit"
    ))
}

#[cfg(unix)]
mod x11 {
    //! The X11 side: a blocking client over a Unix socket, the reader, and the owner thread.

    use std::borrow::Cow;
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use shade_core::{Error, ErrorCode};
    use x11rb_protocol::DiscardMode;
    use x11rb_protocol::connect::Connect;
    use x11rb_protocol::connection::{Connection, ReplyFdKind};
    use x11rb_protocol::id_allocator::IdAllocator;
    use x11rb_protocol::packet_reader::PacketReader;
    use x11rb_protocol::parse_display::{ConnectAddress, parse_display};
    use x11rb_protocol::protocol::bigreq;
    use x11rb_protocol::protocol::xproto::{
        Atom, AtomEnum, ChangePropertyRequest, ChangeWindowAttributesAux,
        ChangeWindowAttributesRequest, ConvertSelectionRequest, CreateWindowAux,
        CreateWindowRequest, EventMask, GetInputFocusRequest, GetPropertyReply, GetPropertyRequest,
        GetSelectionOwnerRequest, InternAtomRequest, PROPERTY_NOTIFY_EVENT, PropMode, Property,
        PropertyNotifyEvent, QueryExtensionRequest, SELECTION_CLEAR_EVENT, SELECTION_NOTIFY_EVENT,
        SELECTION_REQUEST_EVENT, SelectionClearEvent, SelectionNotifyEvent, SelectionRequestEvent,
        SendEventRequest, SetSelectionOwnerRequest, Window, WindowClass,
    };
    use x11rb_protocol::x11_utils::{ReplyRequest, Request, TryParse, VoidRequest};
    use x11rb_protocol::xauth::Family;

    use super::{Offer, Selection, format, io, too_big};

    /// How long one step (a reply, a conversion, an `INCR` chunk) may take.
    const STEP_TIMEOUT: Duration = Duration::from_secs(5);
    /// How long an owner keeps an unfinished `INCR` transfer before giving up on it.
    const TRANSFER_TIMEOUT: Duration = Duration::from_secs(60);
    /// The largest property the owner writes in one request. Bigger data goes `INCR`.
    ///
    /// With BIG-REQUESTS this is about 16 MB, so `INCR` is rare. That matters on GNOME: Mutter
    /// stalls a Wayland paste when an `INCR` chunk arrives while the paste is waiting for
    /// data, which small chunks hit every time.
    const MAX_CHUNK: usize = 16 << 20;
    /// The property Shade's requests land in.
    const PROPERTY: &str = "SHADE_CLIPBOARD";
    const NONE: Atom = 0;
    const CURRENT_TIME: u32 = 0;

    /// [`Selection`] over the X11 `CLIPBOARD` selection.
    ///
    /// Every call opens its own connection, so a broken one never sticks. When there is no
    /// display to reach (no `$DISPLAY`, no socket, the server refused us) calls answer
    /// `unsupported`; a connection that fails midway answers `io`.
    #[derive(Debug, Clone, Default)]
    pub struct X11Selection {
        display: Option<String>,
    }

    impl X11Selection {
        /// The selection on the display named by `$DISPLAY`.
        pub fn new() -> X11Selection {
            X11Selection { display: None }
        }

        /// The selection on the display `name`, such as `":1"`.
        pub fn with_display(name: impl Into<String>) -> X11Selection {
            X11Selection {
                display: Some(name.into()),
            }
        }
    }

    impl Selection for X11Selection {
        fn formats(&mut self) -> Result<Vec<String>, Error> {
            let mut conn = Conn::open(self.display.as_deref())?;
            let mut names = vec![PROPERTY, "CLIPBOARD", "TARGETS", "INCR"];
            names.extend(format::KNOWN);
            let atoms = conn.intern(&names)?;
            let [prop, clipboard, targets, incr, known @ ..] = atoms.as_slice() else {
                return Err(io("X11 did not intern the clipboard atoms"));
            };
            let (prop, clipboard, targets, incr) = (*prop, *clipboard, *targets, *incr);
            if conn.owner(clipboard)? == NONE {
                return Ok(Vec::new());
            }
            let window = conn.window()?;
            let Some((data, _)) = conn.convert(window, clipboard, targets, prop, incr, 1 << 20)?
            else {
                return Ok(Vec::new());
            };
            let mut found: Vec<String> = Vec::new();
            for f in atoms_of(&data)
                .filter_map(|a| known.iter().position(|k| *k == a))
                .filter_map(|i| format::KNOWN.get(i))
            {
                if !found.iter().any(|g| g == f) {
                    found.push(f.to_string());
                }
            }
            Ok(found)
        }

        fn fetch(&mut self, format: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
            check_name(format)?;
            let mut conn = Conn::open(self.display.as_deref())?;
            let atoms = conn.intern(&[PROPERTY, "CLIPBOARD", "INCR", format])?;
            let &[prop, clipboard, incr, target] = atoms.as_slice() else {
                return Err(io("X11 did not intern the clipboard atoms"));
            };
            let window = conn.window()?;
            Ok(conn
                .convert(window, clipboard, target, prop, incr, limit)?
                .map(|(data, _)| data))
        }

        fn offer(&mut self, offers: Vec<Offer>) -> Result<(), Error> {
            for o in &offers {
                check_name(&o.format)?;
            }
            let mut conn = Conn::open(self.display.as_deref())?;
            let mut names: Vec<&str> = vec!["CLIPBOARD", "TARGETS", "INCR"];
            names.extend(offers.iter().map(|o| o.format.as_str()));
            let atoms = conn.intern(&names)?;
            let [clipboard, targets, incr, offered @ ..] = atoms.as_slice() else {
                return Err(io("X11 did not intern the clipboard atoms"));
            };
            let (clipboard, targets, incr) = (*clipboard, *targets, *incr);
            let window = conn.window()?;
            conn.void(SetSelectionOwnerRequest {
                owner: window,
                selection: clipboard,
                time: CURRENT_TIME,
            })?;
            if conn.owner(clipboard)? != window {
                return Err(io("another app kept the clipboard"));
            }
            let owner = Owner {
                window,
                selection: clipboard,
                targets,
                incr,
                chunk: conn.chunk(),
                offers: offered
                    .iter()
                    .zip(offers)
                    .map(|(&atom, o)| (atom, o.bytes))
                    .collect(),
                transfers: Vec::new(),
            };
            std::thread::Builder::new()
                .name("shade-clipboard".into())
                .spawn(move || serve(conn, owner))
                .map(|_| ())
                .map_err(|e| io(format!("cannot start the clipboard thread: {e}")))
        }
    }

    /// Answers paste requests until another app takes the clipboard or the server goes away.
    fn serve(mut conn: Conn, mut owner: Owner) {
        loop {
            let Ok(event) = conn.next_event(None) else {
                return;
            };
            let now = Instant::now();
            let outs = match event.first().map(|t| t & 0x7f) {
                Some(SELECTION_REQUEST_EVENT) => match SelectionRequestEvent::try_parse(&event) {
                    Ok((e, _)) => owner.on_request(&e, now),
                    Err(_) => Vec::new(),
                },
                Some(PROPERTY_NOTIFY_EVENT) => match PropertyNotifyEvent::try_parse(&event) {
                    Ok((e, _)) => owner.on_property(e.window, e.atom, e.state, now),
                    Err(_) => Vec::new(),
                },
                Some(SELECTION_CLEAR_EVENT) => match SelectionClearEvent::try_parse(&event) {
                    Ok((e, _)) if e.owner == owner.window && e.selection == owner.selection => {
                        return;
                    }
                    _ => Vec::new(),
                },
                // Errors (a requestor that vanished mid-paste) and other events.
                _ => Vec::new(),
            };
            for out in outs {
                if conn.apply(out).is_err() {
                    return;
                }
            }
        }
    }

    /// What the owner asks the server to do.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) enum Out {
        /// Replace `property` on `window` with `data`.
        Put {
            window: Window,
            property: Atom,
            ty: Atom,
            format: u8,
            data: Vec<u8>,
        },
        /// Watch `window` for property changes (an `INCR` transfer starts).
        Listen(Window),
        /// Tell the requestor its conversion is done (`property` is `NONE` on refusal).
        Notify {
            requestor: Window,
            selection: Atom,
            target: Atom,
            property: Atom,
            time: u32,
        },
    }

    /// One unfinished `INCR` transfer.
    #[derive(Debug)]
    struct Transfer {
        requestor: Window,
        property: Atom,
        ty: Atom,
        data: Arc<[u8]>,
        sent: usize,
        started: Instant,
    }

    /// The selection owner's state, free of I/O so it is tested without a display.
    #[derive(Debug)]
    pub(super) struct Owner {
        pub(super) window: Window,
        pub(super) selection: Atom,
        pub(super) targets: Atom,
        pub(super) incr: Atom,
        pub(super) chunk: usize,
        pub(super) offers: Vec<(Atom, Arc<[u8]>)>,
        transfers: Vec<Transfer>,
    }

    impl Owner {
        #[cfg(test)]
        pub(super) fn new(
            window: Window,
            selection: Atom,
            targets: Atom,
            incr: Atom,
            chunk: usize,
            offers: Vec<(Atom, Arc<[u8]>)>,
        ) -> Owner {
            Owner {
                window,
                selection,
                targets,
                incr,
                chunk,
                offers,
                transfers: Vec::new(),
            }
        }

        /// Answers one `SelectionRequest`.
        pub(super) fn on_request(&mut self, r: &SelectionRequestEvent, now: Instant) -> Vec<Out> {
            self.expire(now);
            // ICCCM: an obsolete client may send no property; use the target as one.
            let property = if r.property == NONE {
                r.target
            } else {
                r.property
            };
            let notify = |property| Out::Notify {
                requestor: r.requestor,
                selection: r.selection,
                target: r.target,
                property,
                time: r.time,
            };
            if r.owner != self.window || r.selection != self.selection {
                return vec![notify(NONE)];
            }
            if r.target == self.targets {
                let mut list = vec![self.targets];
                list.extend(self.offers.iter().map(|(a, _)| *a));
                let data = list.iter().flat_map(|a| a.to_ne_bytes()).collect();
                return vec![
                    Out::Put {
                        window: r.requestor,
                        property,
                        ty: AtomEnum::ATOM.into(),
                        format: 32,
                        data,
                    },
                    notify(property),
                ];
            }
            let Some((ty, bytes)) = self.offers.iter().find(|(a, _)| *a == r.target).cloned()
            else {
                return vec![notify(NONE)];
            };
            if bytes.len() <= self.chunk {
                return vec![
                    Out::Put {
                        window: r.requestor,
                        property,
                        ty,
                        format: 8,
                        data: bytes.to_vec(),
                    },
                    notify(property),
                ];
            }
            let Ok(len) = u32::try_from(bytes.len()) else {
                return vec![notify(NONE)];
            };
            self.transfers
                .retain(|t| (t.requestor, t.property) != (r.requestor, property));
            self.transfers.push(Transfer {
                requestor: r.requestor,
                property,
                ty,
                data: bytes,
                sent: 0,
                started: now,
            });
            vec![
                Out::Listen(r.requestor),
                Out::Put {
                    window: r.requestor,
                    property,
                    ty: self.incr,
                    format: 32,
                    data: len.to_ne_bytes().to_vec(),
                },
                notify(property),
            ]
        }

        /// Sends the next `INCR` chunk when a requestor deletes the last one.
        pub(super) fn on_property(
            &mut self,
            window: Window,
            atom: Atom,
            state: Property,
            now: Instant,
        ) -> Vec<Out> {
            self.expire(now);
            if state != Property::DELETE {
                return Vec::new();
            }
            let Some(i) = self
                .transfers
                .iter()
                .position(|t| t.requestor == window && t.property == atom)
            else {
                return Vec::new();
            };
            let Some(t) = self.transfers.get_mut(i) else {
                return Vec::new();
            };
            let end = (t.sent + self.chunk).min(t.data.len());
            let data = t.data.get(t.sent..end).unwrap_or_default().to_vec();
            let out = Out::Put {
                window,
                property: atom,
                ty: t.ty,
                format: 8,
                data,
            };
            if t.sent == end {
                // The zero-length chunk just queued ends the transfer.
                self.transfers.remove(i);
            } else {
                t.sent = end;
                t.started = now;
            }
            vec![out]
        }

        /// How many `INCR` transfers are unfinished.
        #[cfg(test)]
        pub(super) fn transfers(&self) -> usize {
            self.transfers.len()
        }

        fn expire(&mut self, now: Instant) {
            self.transfers
                .retain(|t| now.saturating_duration_since(t.started) < TRANSFER_TIMEOUT);
        }
    }

    /// The atoms in a format-32 property, such as a `TARGETS` reply.
    pub(super) fn atoms_of(data: &[u8]) -> impl Iterator<Item = Atom> + '_ {
        data.as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_ne_bytes(*b))
    }

    /// X11 atom names carry a 16-bit length; the serializer panics past it.
    fn check_name(name: &str) -> Result<(), Error> {
        match u16::try_from(name.len()) {
            Ok(_) => Ok(()),
            Err(_) => Err(io("clipboard format name is too long")),
        }
    }

    fn unsupported(message: impl Into<String>) -> Error {
        Error::new(ErrorCode::Unsupported, message)
    }

    /// A blocking X11 connection.
    struct Conn {
        stream: UnixStream,
        proto: Connection,
        packets: PacketReader,
        ids: IdAllocator,
        root: Window,
        max_request_bytes: usize,
        /// The BIG-REQUESTS major opcode, passed to every `serialize` call. Only the
        /// extension's own request reads it; core requests ignore it.
        opcode_offset: Option<u8>,
        /// Whether BIG-REQUESTS is on, so long requests use the 32-bit length form.
        big: bool,
    }

    impl Conn {
        /// Connects to `display`, or `$DISPLAY` when `None`.
        fn open(display: Option<&str>) -> Result<Conn, Error> {
            let parsed = parse_display(display)
                .map_err(|e| unsupported(format!("no X11 display for the clipboard: {e}")))?;
            let mut stream = None;
            for address in parsed.connect_instruction() {
                if let ConnectAddress::Socket(path) = address
                    && let Ok(s) = connect_unix(&path)
                {
                    stream = Some(s);
                    break;
                }
            }
            let mut stream = stream.ok_or_else(|| {
                unsupported(format!(
                    "cannot reach X11 display :{} for the clipboard",
                    parsed.display
                ))
            })?;
            stream
                .set_write_timeout(Some(STEP_TIMEOUT))
                .and_then(|()| stream.set_read_timeout(Some(STEP_TIMEOUT)))
                .map_err(|e| io(format!("X11 socket: {e}")))?;
            let host = hostname();
            let (mut connect, request) =
                Connect::new(Family::LOCAL, host.as_bytes(), parsed.display)
                    .map_err(|e| unsupported(format!("X11 authorisation: {e}")))?;
            stream
                .write_all(&request)
                .map_err(|e| unsupported(format!("X11 handshake: {e}")))?;
            loop {
                let buf = connect.buffer();
                if buf.is_empty() {
                    break;
                }
                match stream.read(buf) {
                    Ok(0) => return Err(unsupported("the X11 server closed the handshake")),
                    Ok(n) => {
                        if connect.advance(n) {
                            break;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => return Err(unsupported(format!("X11 handshake: {e}"))),
                }
            }
            let setup = connect
                .into_setup()
                .map_err(|e| unsupported(format!("the X11 server refused Shade: {e}")))?;
            let ids = IdAllocator::new(setup.resource_id_base, setup.resource_id_mask)
                .map_err(|e| io(format!("X11 setup: {e}")))?;
            let root = setup
                .roots
                .first()
                .map(|s| s.root)
                .ok_or_else(|| unsupported("the X11 display has no screen"))?;
            Ok(Conn {
                stream,
                proto: Connection::new(),
                packets: PacketReader::new(),
                ids,
                root,
                max_request_bytes: usize::from(setup.maximum_request_length) * 4,
                opcode_offset: None,
                big: false,
            }
            .enable_big_requests())
        }

        /// Turns on BIG-REQUESTS when the server has it, raising the request size cap. A
        /// server without it keeps the core cap.
        fn enable_big_requests(mut self) -> Conn {
            let query = QueryExtensionRequest {
                name: Cow::Borrowed(bigreq::X11_EXTENSION_NAME.as_bytes()),
            };
            let Ok(ext) = self.reply(query) else {
                return self;
            };
            if !ext.present {
                return self;
            }
            self.opcode_offset = Some(ext.major_opcode);
            if let Ok(enabled) = self.reply(bigreq::EnableRequest) {
                let words = usize::try_from(enabled.maximum_request_length).unwrap_or(0);
                self.max_request_bytes = self.max_request_bytes.max(words.saturating_mul(4));
                self.big = true;
            }
            self
        }

        /// The largest property chunk one request may carry.
        fn chunk(&self) -> usize {
            self.max_request_bytes
                .saturating_sub(64)
                .clamp(4096, MAX_CHUNK)
        }

        fn send<R: Request>(&mut self, request: R, kind: ReplyFdKind) -> Result<u64, Error> {
            let seq = loop {
                match self.proto.send_request(kind) {
                    Some(seq) => break seq,
                    None => self.sync()?,
                }
            };
            let (bytes, _fds) = request.serialize(self.opcode_offset.unwrap_or(0));
            let bytes = if self.big { big_request(bytes) } else { bytes };
            self.stream
                .write_all(&bytes)
                .map_err(|e| io(format!("X11 write: {e}")))?;
            Ok(seq)
        }

        /// Round-trips once, which lets the sequence numbers catch up.
        fn sync(&mut self) -> Result<(), Error> {
            let seq = self.send(GetInputFocusRequest, ReplyFdKind::ReplyWithoutFDs)?;
            self.wait(seq).map(|_| ())
        }

        /// Sends a request without reply. Its errors arrive as events, where `next_event`
        /// callers see them.
        fn void<R: VoidRequest>(&mut self, request: R) -> Result<(), Error> {
            let seq = self.send(request, ReplyFdKind::NoReply)?;
            self.proto.discard_reply(seq, DiscardMode::DiscardReply);
            Ok(())
        }

        fn reply<R: ReplyRequest>(&mut self, request: R) -> Result<R::Reply, Error> {
            let seq = self.send(request, ReplyFdKind::ReplyWithoutFDs)?;
            let buf = self.wait(seq)?;
            R::Reply::try_parse(&buf)
                .map(|(r, _)| r)
                .map_err(|e| io(format!("bad X11 reply: {e}")))
        }

        /// The reply to request `seq`; an X11 error fails with `io`.
        fn wait(&mut self, seq: u64) -> Result<Vec<u8>, Error> {
            let deadline = Instant::now() + STEP_TIMEOUT;
            loop {
                if let Some((buf, _fds)) = self.proto.poll_for_reply_or_error(seq) {
                    if buf.first() == Some(&0) {
                        return Err(x_error(&buf));
                    }
                    return Ok(buf);
                }
                self.read_packet(Some(deadline))?;
            }
        }

        /// The next event (or error for a request without reply); `None` waits forever.
        fn next_event(&mut self, deadline: Option<Instant>) -> Result<Vec<u8>, Error> {
            loop {
                if let Some((event, _seq)) = self.proto.poll_for_event_with_sequence() {
                    return Ok(event);
                }
                self.read_packet(deadline)?;
            }
        }

        fn read_packet(&mut self, deadline: Option<Instant>) -> Result<(), Error> {
            loop {
                let timeout = match deadline {
                    Some(d) => {
                        let left = d.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            return Err(timed_out());
                        }
                        Some(left)
                    }
                    None => None,
                };
                self.stream
                    .set_read_timeout(timeout)
                    .map_err(|e| io(format!("X11 socket: {e}")))?;
                let buf = self.packets.buffer();
                match self.stream.read(buf) {
                    Ok(0) => return Err(io("the X11 server closed the connection")),
                    Ok(n) => {
                        if let Some(packet) = self.packets.advance(n) {
                            self.proto.enqueue_packet(packet);
                            return Ok(());
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        return Err(timed_out());
                    }
                    Err(e) => return Err(io(format!("X11 read: {e}"))),
                }
            }
        }

        fn intern(&mut self, names: &[&str]) -> Result<Vec<Atom>, Error> {
            let mut seqs = Vec::with_capacity(names.len());
            for name in names {
                let request = InternAtomRequest {
                    only_if_exists: false,
                    name: Cow::Borrowed(name.as_bytes()),
                };
                seqs.push(self.send(request, ReplyFdKind::ReplyWithoutFDs)?);
            }
            seqs.into_iter()
                .map(|seq| {
                    let buf = self.wait(seq)?;
                    x11rb_protocol::protocol::xproto::InternAtomReply::try_parse(&buf)
                        .map(|(r, _)| r.atom)
                        .map_err(|e| io(format!("bad X11 reply: {e}")))
                })
                .collect()
        }

        fn owner(&mut self, selection: Atom) -> Result<Window, Error> {
            Ok(self.reply(GetSelectionOwnerRequest { selection })?.owner)
        }

        /// A hidden input-only window that hears its own property changes.
        fn window(&mut self) -> Result<Window, Error> {
            let wid = self.ids.generate_id().ok_or_else(|| io("out of X11 ids"))?;
            self.void(CreateWindowRequest {
                depth: 0,
                wid,
                parent: self.root,
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                border_width: 0,
                class: WindowClass::INPUT_ONLY,
                visual: 0,
                value_list: Cow::Owned(
                    CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                ),
            })?;
            Ok(wid)
        }

        /// Asks the owner for `target` and reads the answer, following `INCR`. `None` when
        /// the owner refuses.
        fn convert(
            &mut self,
            window: Window,
            selection: Atom,
            target: Atom,
            prop: Atom,
            incr: Atom,
            limit: usize,
        ) -> Result<Option<(Vec<u8>, u8)>, Error> {
            self.void(ConvertSelectionRequest {
                requestor: window,
                selection,
                target,
                property: prop,
                time: CURRENT_TIME,
            })?;
            let deadline = Instant::now() + STEP_TIMEOUT;
            loop {
                let event = self.next_event(Some(deadline))?;
                match event.first().map(|t| t & 0x7f) {
                    Some(0) => return Err(x_error(&event)),
                    Some(SELECTION_NOTIFY_EVENT) => {
                        let (n, _) = SelectionNotifyEvent::try_parse(&event)
                            .map_err(|e| io(format!("bad X11 event: {e}")))?;
                        if n.requestor == window && n.selection == selection {
                            if n.property == NONE {
                                return Ok(None);
                            }
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let first = self.take(window, prop, limit)?;
            if first.type_ != incr {
                return Ok(Some((first.value, first.format)));
            }
            // INCR: taking the property started the transfer; each new value is a chunk and
            // an empty one ends it.
            let mut data = Vec::new();
            let mut format = 8;
            loop {
                self.wait_new_value(window, prop)?;
                let chunk = self.take(window, prop, limit.saturating_sub(data.len()))?;
                if chunk.value.is_empty() {
                    return Ok(Some((data, format)));
                }
                format = chunk.format;
                data.extend_from_slice(&chunk.value);
            }
        }

        fn wait_new_value(&mut self, window: Window, prop: Atom) -> Result<(), Error> {
            let deadline = Instant::now() + STEP_TIMEOUT;
            loop {
                let event = self.next_event(Some(deadline))?;
                match event.first().map(|t| t & 0x7f) {
                    Some(0) => return Err(x_error(&event)),
                    Some(PROPERTY_NOTIFY_EVENT) => {
                        let (p, _) = PropertyNotifyEvent::try_parse(&event)
                            .map_err(|e| io(format!("bad X11 event: {e}")))?;
                        if p.window == window && p.atom == prop && p.state == Property::NEW_VALUE {
                            return Ok(());
                        }
                    }
                    _ => {}
                }
            }
        }

        /// Reads and deletes `prop`, failing with `io` before reading over `limit` bytes.
        fn take(
            &mut self,
            window: Window,
            prop: Atom,
            limit: usize,
        ) -> Result<GetPropertyReply, Error> {
            let head = self.reply(GetPropertyRequest {
                delete: false,
                window,
                property: prop,
                type_: AtomEnum::ANY.into(),
                long_offset: 0,
                long_length: 0,
            })?;
            let size = usize::try_from(head.bytes_after).unwrap_or(usize::MAX);
            if size > limit {
                self.void(x11rb_protocol::protocol::xproto::DeletePropertyRequest {
                    window,
                    property: prop,
                })?;
                return Err(too_big());
            }
            self.reply(GetPropertyRequest {
                delete: true,
                window,
                property: prop,
                type_: AtomEnum::ANY.into(),
                long_offset: 0,
                long_length: head.bytes_after.div_ceil(4),
            })
        }

        fn apply(&mut self, out: Out) -> Result<(), Error> {
            match out {
                Out::Put {
                    window,
                    property,
                    ty,
                    format,
                    data,
                } => {
                    // The serializer asserts that `data_len` matches, so check it here.
                    let unit = usize::from(format / 8).max(1);
                    if data.len() % unit != 0 {
                        return Err(io("clipboard chunk is not a whole number of items"));
                    }
                    let data_len = u32::try_from(data.len() / unit)
                        .map_err(|_| io("clipboard chunk is too large"))?;
                    self.void(ChangePropertyRequest {
                        mode: PropMode::REPLACE,
                        window,
                        property,
                        type_: ty,
                        format,
                        data_len,
                        data: Cow::Owned(data),
                    })
                }
                Out::Listen(window) => self.void(ChangeWindowAttributesRequest {
                    window,
                    value_list: Cow::Owned(
                        ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                    ),
                }),
                Out::Notify {
                    requestor,
                    selection,
                    target,
                    property,
                    time,
                } => {
                    let event: [u8; 32] = SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time,
                        requestor,
                        selection,
                        target,
                        property,
                    }
                    .into();
                    self.void(SendEventRequest {
                        propagate: false,
                        destination: requestor,
                        event_mask: EventMask::NO_EVENT,
                        event: Cow::Owned(event),
                    })
                }
            }
        }
    }

    /// Rewrites a request whose length overflowed the 16-bit field (the serializer leaves it
    /// 0) into the BIG-REQUESTS form: a zero field, then the 32-bit length in words.
    pub(super) fn big_request(mut bytes: Vec<u8>) -> Vec<u8> {
        if bytes.len() < 4 || bytes.get(2..4) != Some(&[0, 0][..]) {
            return bytes;
        }
        let Ok(words) = u32::try_from(bytes.len() / 4 + 1) else {
            return bytes;
        };
        bytes.splice(4..4, words.to_ne_bytes());
        bytes
    }

    /// Connects to an X11 socket: the abstract name first (what Xwayland listens on), then
    /// the file.
    fn connect_unix(path: &str) -> std::io::Result<UnixStream> {
        #[cfg(target_os = "linux")]
        {
            use std::os::linux::net::SocketAddrExt;
            use std::os::unix::net::SocketAddr;
            if let Ok(addr) = SocketAddr::from_abstract_name(path.as_bytes())
                && let Ok(stream) = UnixStream::connect_addr(&addr)
            {
                return Ok(stream);
            }
        }
        UnixStream::connect(path)
    }

    /// The host name Xauthority entries are keyed by.
    fn hostname() -> String {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .map(|h| h.trim().to_string())
            .unwrap_or_default()
    }

    fn timed_out() -> Error {
        io("the clipboard did not answer in time")
    }

    fn x_error(packet: &[u8]) -> Error {
        let code = packet.get(1).copied().unwrap_or(0);
        let major = packet.get(10).copied().unwrap_or(0);
        io(format!("X11 error {code} on request {major}"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use x11rb_protocol::protocol::xproto::{
        Property, SELECTION_REQUEST_EVENT, SelectionRequestEvent,
    };

    use super::x11::{Out, Owner, atoms_of, big_request};

    const WIN: u32 = 10;
    const CLIP: u32 = 100;
    const TARGETS: u32 = 101;
    const INCR: u32 = 102;
    const UTF8: u32 = 200;
    const PNG: u32 = 201;
    const REQ: u32 = 50;
    const PROP: u32 = 60;

    fn owner(chunk: usize) -> Owner {
        Owner::new(
            WIN,
            CLIP,
            TARGETS,
            INCR,
            chunk,
            vec![
                (UTF8, Arc::from(&b"#3584e4"[..])),
                (PNG, Arc::from(&[7u8; 10][..])),
            ],
        )
    }

    fn request(target: u32, property: u32) -> SelectionRequestEvent {
        SelectionRequestEvent {
            response_type: SELECTION_REQUEST_EVENT,
            sequence: 0,
            time: 9,
            owner: WIN,
            requestor: REQ,
            selection: CLIP,
            target,
            property,
        }
    }

    fn notify(target: u32, property: u32) -> Out {
        Out::Notify {
            requestor: REQ,
            selection: CLIP,
            target,
            property,
            time: 9,
        }
    }

    fn put(ty: u32, format: u8, data: &[u8]) -> Out {
        Out::Put {
            window: REQ,
            property: PROP,
            ty,
            format,
            data: data.to_vec(),
        }
    }

    #[test]
    fn targets_lists_every_offer() {
        let now = Instant::now();
        let outs = owner(64).on_request(&request(TARGETS, PROP), now);
        let Some(Out::Put { data, format, .. }) = outs.first() else {
            panic!("no property written: {outs:?}");
        };
        assert_eq!(*format, 32);
        assert_eq!(atoms_of(data).collect::<Vec<_>>(), [TARGETS, UTF8, PNG]);
        assert_eq!(outs.get(1), Some(&notify(TARGETS, PROP)));
    }

    #[test]
    fn a_small_offer_goes_in_one_property() {
        let outs = owner(64).on_request(&request(UTF8, PROP), Instant::now());
        assert_eq!(outs, [put(UTF8, 8, b"#3584e4"), notify(UTF8, PROP)]);
    }

    #[test]
    fn no_property_means_the_target_names_it() {
        let outs = owner(64).on_request(&request(UTF8, 0), Instant::now());
        assert_eq!(outs.last(), Some(&notify(UTF8, UTF8)));
    }

    #[test]
    fn unknown_targets_and_other_selections_are_refused() {
        let mut o = owner(64);
        let now = Instant::now();
        assert_eq!(o.on_request(&request(999, PROP), now), [notify(999, 0)]);
        let mut primary = request(UTF8, PROP);
        primary.selection = 1;
        let refused = o.on_request(&primary, now);
        assert!(matches!(
            refused.as_slice(),
            [Out::Notify { property: 0, .. }]
        ));
    }

    #[test]
    fn large_offers_go_incr_in_chunks_then_end_empty() {
        let mut o = owner(4);
        let now = Instant::now();
        let outs = o.on_request(&request(PNG, PROP), now);
        assert_eq!(
            outs,
            [
                Out::Listen(REQ),
                put(INCR, 32, &10u32.to_ne_bytes()),
                notify(PNG, PROP)
            ]
        );
        // A new value on the requestor is not our cue; a delete is.
        assert!(
            o.on_property(REQ, PROP, Property::NEW_VALUE, now)
                .is_empty()
        );
        let mut got = Vec::new();
        loop {
            let outs = o.on_property(REQ, PROP, Property::DELETE, now);
            let [Out::Put { data, ty, .. }] = outs.as_slice() else {
                panic!("expected one chunk: {outs:?}");
            };
            assert_eq!(*ty, PNG);
            if data.is_empty() {
                break;
            }
            assert!(data.len() <= 4);
            got.extend_from_slice(data);
        }
        assert_eq!(got, [7u8; 10]);
        assert_eq!(o.transfers(), 0);
        assert!(o.on_property(REQ, PROP, Property::DELETE, now).is_empty());
    }

    #[test]
    fn stale_incr_transfers_are_dropped() {
        let mut o = owner(4);
        let start = Instant::now();
        o.on_request(&request(PNG, PROP), start);
        assert_eq!(o.transfers(), 1);
        let later = start + Duration::from_secs(120);
        assert!(o.on_property(REQ, PROP, Property::DELETE, later).is_empty());
        assert_eq!(o.transfers(), 0);
    }

    #[test]
    fn long_requests_get_the_big_requests_length() {
        let short = vec![18, 0, 2, 0, 1, 2, 3, 4];
        assert_eq!(big_request(short.clone()), short);
        // 8 bytes whose length field overflowed (0): 2 words + 1 for the extra field.
        let long = vec![18, 0, 0, 0, 9, 9, 9, 9];
        let out = big_request(long);
        assert_eq!(out.len(), 12);
        assert_eq!(&out[..4], &[18, 0, 0, 0]);
        assert_eq!(u32::from_ne_bytes([out[4], out[5], out[6], out[7]]), 3);
        assert_eq!(&out[8..], &[9, 9, 9, 9]);
        assert_eq!(big_request(vec![1, 2]), vec![1, 2]);
    }
}
