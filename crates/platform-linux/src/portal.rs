//! xdg-desktop-portal plumbing shared by every portal service.
//!
//! - One session bus connection for the whole process ([`connection`]), opened on first use.
//! - [`block_on`], which runs one portal call to its end on the calling thread. zbus runs on
//!   its own `async-io` executor thread, so there is no tokio and no runtime to set up.
//! - [`Parent`], the window handle a portal dialog is placed over.
//! - [`Failure`], what can go wrong, and its mapping to Anchan's error codes: a dismissed
//!   dialog is `cancelled`, a refusal is `permission_denied`, no bus or no portal is
//!   `unsupported`, and anything else is `io`.
//! - [`PortalBackend`], the seam between Anchan's services and the bus. [`DesktopPortal`] is
//!   the real one; tests use a fake, so request building and response handling run with no
//!   bus.

use std::fmt;
use std::future::Future;
use std::sync::OnceLock;

use anchan_core::{Error, ErrorCode};
use ashpd::WindowIdentifier;
use ashpd::desktop::Color as PortalColor;
use ashpd::desktop::ResponseError;
use ashpd::desktop::screenshot::Screenshot as PortalScreenshot;

/// The window a portal dialog belongs to, in the portal's "parent window" string form.
///
/// GNOME puts the dialog over this window and makes it modal to it. Without one the dialog
/// stands alone, which is fine for a tray or CLI start.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Parent {
    /// An X11 window id (`x11:<hex>`), such as an Xwayland window.
    X11(u64),
    /// A handle exported with `xdg-foreign` (`wayland:<handle>`).
    Wayland(String),
}

impl Parent {
    /// Parses the portal string form, `x11:<hex id>` or `wayland:<handle>`. Anything else is
    /// `bad_params`.
    pub fn parse(text: &str) -> Result<Parent, Error> {
        if let Some(hex) = text.strip_prefix("x11:") {
            let digits = hex
                .strip_prefix("0x")
                .or_else(|| hex.strip_prefix("0X"))
                .unwrap_or(hex);
            return u64::from_str_radix(digits, 16)
                .map(Parent::X11)
                .map_err(|_| Error::bad_params(format!("`{text}` is not an X11 window id")));
        }
        match text.strip_prefix("wayland:") {
            Some(handle) if !handle.is_empty() => Ok(Parent::Wayland(handle.to_string())),
            _ => Err(Error::bad_params(format!(
                "`{text}` is not a parent window: use `x11:<hex>` or `wayland:<handle>`"
            ))),
        }
    }

    /// The handle in ashpd's form.
    pub(crate) fn identifier(&self) -> Option<WindowIdentifier> {
        match self {
            Parent::X11(xid) => std::os::raw::c_ulong::try_from(*xid)
                .ok()
                .map(WindowIdentifier::from_xid),
            Parent::Wayland(handle) => {
                Some(WindowIdentifier::from_xdg_foreign_exported(handle.clone()))
            }
        }
    }
}

impl fmt::Display for Parent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Parent::X11(xid) => write!(f, "x11:{xid:x}"),
            Parent::Wayland(handle) => write!(f, "wayland:{handle}"),
        }
    }
}

/// Why a portal call did not return its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The user dismissed the dialog (portal response 1). Maps to `cancelled`.
    Cancelled,
    /// The portal or the user's permission settings refused (portal response 2, or
    /// `NotAllowed` / `AccessDenied`). Maps to `permission_denied`.
    Refused(String),
    /// No session bus, no portal frontend, or no backend for this portal interface. Maps to
    /// `unsupported`.
    Missing(String),
    /// Anything else on the bus, such as a dropped connection. Maps to `io`.
    Bus(String),
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Error {
        match failure {
            Failure::Cancelled => {
                Error::new(ErrorCode::Cancelled, "the portal dialog was dismissed")
            }
            Failure::Refused(why) => Error::new(
                ErrorCode::PermissionDenied,
                format!("the portal refused: {why}"),
            ),
            Failure::Missing(why) => Error::new(
                ErrorCode::Unsupported,
                format!("no desktop portal for this: {why}"),
            ),
            Failure::Bus(why) => Error::new(ErrorCode::Io, format!("portal call failed: {why}")),
        }
    }
}

/// One Screenshot portal call, as Anchan builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotCall {
    /// Let the user choose what to capture in the desktop's own UI. Off captures the whole
    /// screen at once.
    pub interactive: bool,
    /// Make the dialog modal to `parent`.
    pub modal: bool,
    /// Whether the caller asked for the mouse pointer. The portal has no such option (GNOME's
    /// interactive UI has its own toggle), so [`DesktopPortal`] cannot pass it on.
    pub pointer: bool,
    /// The window the dialog belongs to.
    pub parent: Option<Parent>,
}

/// One PickColor portal call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PickColorCall {
    /// The window the picker belongs to.
    pub parent: Option<Parent>,
}

/// The seam between Anchan's portal services and D-Bus. Each call blocks until the portal
/// answers (for interactive calls, until the user is done).
pub trait PortalBackend: Send {
    /// Takes a screenshot and returns the URI of the file the portal saved.
    fn screenshot(&mut self, call: &ScreenshotCall) -> Result<String, Failure>;
    /// Lets the user pick a pixel and returns its sRGB red, green and blue in `0..=1`.
    fn pick_color(&mut self, call: &PickColorCall) -> Result<[f64; 3], Failure>;
}

/// The real backend: xdg-desktop-portal over the shared session bus.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopPortal;

impl PortalBackend for DesktopPortal {
    fn screenshot(&mut self, call: &ScreenshotCall) -> Result<String, Failure> {
        let conn = connection()?;
        let request = PortalScreenshot::request()
            .connection(Some(conn))
            .identifier(call.parent.as_ref().and_then(Parent::identifier))
            .interactive(call.interactive)
            .modal(call.modal);
        let shot: PortalScreenshot = answer(async { request.send().await?.response() })?;
        Ok(shot.uri().as_str().to_string())
    }

    fn pick_color(&mut self, call: &PickColorCall) -> Result<[f64; 3], Failure> {
        let conn = connection()?;
        let request = PortalColor::pick()
            .connection(Some(conn))
            .identifier(call.parent.as_ref().and_then(Parent::identifier));
        let color: PortalColor = answer(async { request.send().await?.response() })?;
        Ok([color.red(), color.green(), color.blue()])
    }
}

/// The shared session bus connection, opened on first use. A failed open is not kept, so a
/// later call tries again. No session bus is [`Failure::Missing`].
pub fn connection() -> Result<zbus::Connection, Failure> {
    static SESSION: OnceLock<zbus::Connection> = OnceLock::new();
    if let Some(conn) = SESSION.get() {
        return Ok(conn.clone());
    }
    let conn = block_on(zbus::Connection::session())
        .map_err(|e| Failure::Missing(format!("no session bus ({e})")))?;
    // Another thread may have opened one meanwhile; keep the first.
    Ok(SESSION.get_or_init(|| conn).clone())
}

/// Runs a future to its end on the calling thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    async_io::block_on(future)
}

/// Runs one ashpd call to its end on the calling thread, its error sorted into a [`Failure`].
pub(crate) fn answer<T>(call: impl Future<Output = ashpd::Result<T>>) -> Result<T, Failure> {
    block_on(call).map_err(failure_of)
}

/// D-Bus error names that mean "nothing here answers this portal".
const MISSING_NAMES: &[&str] = &[
    "org.freedesktop.DBus.Error.ServiceUnknown",
    "org.freedesktop.DBus.Error.NameHasNoOwner",
    "org.freedesktop.DBus.Error.UnknownMethod",
    "org.freedesktop.DBus.Error.UnknownInterface",
    "org.freedesktop.DBus.Error.UnknownObject",
];

/// D-Bus error names that mean "refused".
const REFUSED_NAMES: &[&str] = &[
    "org.freedesktop.DBus.Error.AccessDenied",
    "org.freedesktop.portal.Error.NotAllowed",
];

/// Sorts an ashpd error into a [`Failure`].
pub(crate) fn failure_of(err: ashpd::Error) -> Failure {
    use ashpd::PortalError;
    match err {
        ashpd::Error::Response(ResponseError::Cancelled) => Failure::Cancelled,
        ashpd::Error::Response(ResponseError::Other) => {
            Failure::Refused("the request was not allowed".into())
        }
        ashpd::Error::Portal(PortalError::Cancelled(_)) => Failure::Cancelled,
        ashpd::Error::Portal(PortalError::NotAllowed(why)) => Failure::Refused(why),
        ashpd::Error::Portal(PortalError::ZBus(e)) | ashpd::Error::Zbus(e) => failure_of_bus(e),
        e @ (ashpd::Error::PortalNotFound(_) | ashpd::Error::RequiresVersion(_, _)) => {
            Failure::Missing(e.to_string())
        }
        e => Failure::Bus(e.to_string()),
    }
}

fn failure_of_bus(err: zbus::Error) -> Failure {
    let name = match &err {
        zbus::Error::MethodError(name, _, _) => Some(name.as_str().to_string()),
        zbus::Error::FDO(fdo) => Some(zbus::DBusError::name(fdo.as_ref()).as_str().to_string()),
        _ => None,
    };
    match name {
        Some(n) if MISSING_NAMES.contains(&n.as_str()) => Failure::Missing(err.to_string()),
        Some(n) if REFUSED_NAMES.contains(&n.as_str()) => Failure::Refused(err.to_string()),
        _ => match err {
            zbus::Error::Address(_) => Failure::Missing(err.to_string()),
            _ => Failure::Bus(err.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use ashpd::PortalError;
    use ashpd::desktop::ResponseError;

    use super::{Failure, failure_of};

    fn fdo(e: zbus::fdo::Error) -> ashpd::Error {
        ashpd::Error::Zbus(zbus::Error::FDO(Box::new(e)))
    }

    #[test]
    fn responses_map_to_cancel_and_refusal() {
        assert_eq!(
            failure_of(ashpd::Error::Response(ResponseError::Cancelled)),
            Failure::Cancelled
        );
        assert!(matches!(
            failure_of(ashpd::Error::Response(ResponseError::Other)),
            Failure::Refused(_)
        ));
        assert!(matches!(
            failure_of(ashpd::Error::Portal(PortalError::NotAllowed("no".into()))),
            Failure::Refused(_)
        ));
        assert_eq!(
            failure_of(ashpd::Error::Portal(PortalError::Cancelled("x".into()))),
            Failure::Cancelled
        );
    }

    #[test]
    fn a_missing_portal_is_missing() {
        for e in [
            fdo(zbus::fdo::Error::ServiceUnknown("x".into())),
            fdo(zbus::fdo::Error::UnknownInterface("x".into())),
            fdo(zbus::fdo::Error::UnknownMethod("x".into())),
            ashpd::Error::Zbus(zbus::Error::Address("no bus".into())),
            ashpd::Error::RequiresVersion(2, 1),
        ] {
            assert!(matches!(failure_of(e), Failure::Missing(_)));
        }
        assert!(matches!(
            failure_of(fdo(zbus::fdo::Error::AccessDenied("x".into()))),
            Failure::Refused(_)
        ));
    }

    #[test]
    fn other_errors_are_bus_failures() {
        assert!(matches!(
            failure_of(ashpd::Error::NoResponse),
            Failure::Bus(_)
        ));
        assert!(matches!(
            failure_of(fdo(zbus::fdo::Error::Failed("x".into()))),
            Failure::Bus(_)
        ));
        assert!(matches!(
            failure_of(ashpd::Error::Portal(PortalError::Failed("x".into()))),
            Failure::Bus(_)
        ));
    }
}
