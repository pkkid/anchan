//! Launch: the shortcut lines (`anchan pick`, `anchan snap`, `anchan ruler`) and the test-only
//! headless primary `anchan serve`.
//!
//! A launch is one command (`Launch`). Anchan first settles which process is primary through
//! single instance (`Single`):
//!
//! - **Secondary**: another Anchan runs. The command is forwarded to it, its envelope printed,
//!   and this process exits at once. That is what makes a GNOME shortcut feel instant.
//! - **Primary**: this process runs the command itself, on a session over the desktop
//!   platform (`anchan_platform_linux::platform()`) with the UI, or over a Fixture with no
//!   window when `--screen` is given. Either way it then serves requests later launches
//!   forward, until its last window closes (headless: until the loupe closes).
//!
//! Single instance is D-Bus name ownership on Linux. `ANCHAN_INSTANCE=control` picks the
//! loopback control channel instead (tests, and the fallback when there is no session bus).
//! A forward that fails because the primary went away settles again, so a dead instance never
//! blocks a launch: the stale one is replaced and this process becomes primary.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anchan_control::ControlInstance;
use anchan_core::{Error, ErrorCode, SystemClock};
use anchan_engine::{Config, Envelope, Mode, Session, Tool, WindowRequest};
use anchan_fs::AppDirs;
use anchan_platform::{Fixture, Incoming, Instance, InstanceRequest, Platform, Role};
use serde_json::{Value, json};

use crate::cli::{EXIT_FAILED, EXIT_OK, Usage, cannot_start, envelope_text, write_envelope};

/// Chooses the single-instance transport: `control` or `dbus` (the default on Linux).
pub const INSTANCE_ENV: &str = "ANCHAN_INSTANCE";

/// How long a headless primary waits for a request before it looks at the session again.
const POLL: Duration = Duration::from_millis(100);

/// What a shortcut line asks for: one command, and the window a new primary starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    /// The command id, forwarded as is to a running Anchan.
    pub id: String,
    /// Its params (an object).
    pub params: Value,
    /// The window a new UI primary starts with, run right after it is made (`app.open`,
    /// `snap.open`). `None` when the command opens what it needs itself: it runs before the
    /// UI starts, and the UI starts with the windows it asked for (the loupe, the area selector,
    /// the Snap editor after a capture), so nothing shows while a capture is being taken.
    pub opens: Option<Tool>,
}

impl Launch {
    /// `app.open { tool }`: a new UI primary starts with that tool's window.
    pub fn open(tool: Tool) -> Launch {
        Launch::in_window(tool, "app.open", json!({ "tool": tool }))
    }

    /// `app.open { tool, mode }`: as [`Launch::open`], showing Snap or Pick in `mode`.
    pub fn open_in(tool: Tool, mode: Mode) -> Launch {
        Launch::in_window(tool, "app.open", json!({ "tool": tool, "mode": mode }))
    }

    /// A command a new UI primary runs in `tool`'s window, just after making it
    /// (`snap.open` in the Snap window).
    pub fn in_window(tool: Tool, id: &str, params: Value) -> Launch {
        Launch {
            id: id.to_owned(),
            params,
            opens: Some(tool),
        }
    }

    /// A command that opens what it needs itself (`pick.loupe.open`, `snap.capture`).
    pub fn command(id: &str, params: Value) -> Launch {
        Launch {
            id: id.to_owned(),
            params,
            opens: None,
        }
    }
}

/// Single instance from `ANCHAN_INSTANCE`: D-Bus on Linux, or the control channel.
pub struct Single {
    transport: Transport,
    data_dir: PathBuf,
}

/// The single-instance mechanism behind [`Single`].
enum Transport {
    /// The loopback control channel (`anchan-control`): tests, and Windows and macOS later.
    Control(ControlInstance),
    /// Ownership of `io.github.pkkid.Anchan` on the session bus.
    #[cfg(unix)]
    Dbus(anchan_platform_linux::DbusInstance),
}

impl Single {
    /// The transport `ANCHAN_INSTANCE` asks for (`control`, or `dbus`, the default on Unix),
    /// with the control channel's token file in `data_dir`. An unknown value is a usage
    /// error.
    pub fn from_env(data_dir: &Path) -> Result<Single, Usage> {
        let value = std::env::var(INSTANCE_ENV).ok();
        let transport = match value.as_deref() {
            Some("control") => Transport::Control(ControlInstance::new(data_dir)),
            #[cfg(unix)]
            None | Some("" | "dbus") => {
                Transport::Dbus(anchan_platform_linux::DbusInstance::session())
            }
            #[cfg(not(unix))]
            None | Some("") => Transport::Control(ControlInstance::new(data_dir)),
            Some(other) => {
                return Err(Usage(format!(
                    "{INSTANCE_ENV} must be control or dbus, not '{other}'"
                )));
            }
        };
        Ok(Single {
            transport,
            data_dir: data_dir.to_path_buf(),
        })
    }

    /// The transport as an [`Instance`].
    fn instance(&mut self) -> &mut dyn Instance {
        match &mut self.transport {
            Transport::Control(i) => i,
            #[cfg(unix)]
            Transport::Dbus(i) => i,
        }
    }
}

impl Instance for Single {
    /// Claims single instance. With no session bus, D-Bus falls back to the control channel.
    fn acquire(&mut self) -> Result<Role, Error> {
        match self.instance().acquire() {
            Err(e)
                if e.code == ErrorCode::Unsupported
                    && !matches!(self.transport, Transport::Control(_)) =>
            {
                self.transport = Transport::Control(ControlInstance::new(&self.data_dir));
                self.instance().acquire()
            }
            other => other,
        }
    }

    fn forward(&mut self, request: InstanceRequest) -> Result<String, Error> {
        self.instance().forward(request)
    }

    fn take_requests(&mut self) -> Vec<Incoming> {
        self.instance().take_requests()
    }
}

/// What settling single instance gave.
pub enum Settled {
    /// This process is primary and holds the instance.
    Primary(Box<dyn Instance>),
    /// Another Anchan ran the command; this is its envelope as JSON text.
    Forwarded(String),
}

/// Settles which process runs `launch`: forwards it when another Anchan is primary, and
/// otherwise keeps the claimed instance. `fresh` makes a new, unclaimed instance; a forward
/// that fails because the primary is gone settles once more with a fresh one, so a stale
/// primary is replaced instead of failing the launch. A primary that is alive but fails to
/// answer is reported, never raced by a second primary.
pub fn settle(
    launch: &Launch,
    fresh: &mut dyn FnMut() -> Result<Box<dyn Instance>, Error>,
) -> Result<Settled, Error> {
    let request = InstanceRequest {
        id: launch.id.clone(),
        params: launch.params.to_string(),
    };
    let mut last = None;
    for _ in 0..2 {
        let mut instance = fresh()?;
        match instance.acquire()? {
            Role::Primary => return Ok(Settled::Primary(instance)),
            Role::Secondary => match instance.forward(request.clone()) {
                Ok(envelope) => return Ok(Settled::Forwarded(envelope)),
                Err(e) if e.code == ErrorCode::Io => last = Some(e),
                Err(e) => return Err(e),
            },
        }
    }
    Err(last.unwrap_or_else(|| Error::internal("single instance did not settle")))
}

/// The app dirs, from `ANCHAN_DATA_DIR` and `ANCHAN_CONFIG_DIR` or the platform defaults.
fn dirs() -> Result<AppDirs, Usage> {
    AppDirs::from_env().map_err(cannot_start)
}

/// A session for a primary: the user's config, the system clock, the screenshots dir for
/// saves, and the desktop platform, or a Fixture whose screen is `screen` when given.
fn primary_session(dirs: &AppDirs, screen: Option<&Path>) -> Result<Session, Usage> {
    let config = Config::open_in(dirs).map_err(cannot_start)?;
    let platform = match screen {
        Some(path) => {
            let fixture = Fixture::from_screen_file(path)
                .map_err(|e| Usage(format!("--screen: {}", e.message)))?;
            if let Some(monitors) = dev_monitors() {
                fixture.set_monitors(monitors);
            }
            Platform::fixture(&fixture)
        }
        None => desktop_platform(),
    };
    let session = Session::new()
        .map_err(cannot_start)?
        .with_clock(Arc::new(SystemClock))
        .with_config(config)
        .with_platform(platform);
    // Where `snap.save` puts a document that has no file yet (`~/Pictures/Screenshots`).
    Ok(match dirs.screenshots_dir() {
        Some(dir) => session.with_save_dir(dir),
        None => session,
    })
}

/// Runs the UI over a Fixture whose screen is this PNG, as `--screen` does headless, for a dev
/// run in `scripts/headless-run.sh` (which has no screenshot portal).
const UI_SCREEN_ENV: &str = "ANCHAN_UI_SCREEN";
/// The fixture's monitors for such a run: `name,x,y,width,height` per monitor, separated by
/// `;`, in logical pixels at scale 1. Unset, the layout is unknown (one monitor).
const UI_MONITORS_ENV: &str = "ANCHAN_UI_MONITORS";

/// The monitors [`UI_MONITORS_ENV`] names, when set; a malformed entry is left out.
fn dev_monitors() -> Option<Vec<anchan_platform::Monitor>> {
    let spec = std::env::var(UI_MONITORS_ENV).ok()?;
    Some(spec.split(';').filter_map(parse_monitor).collect())
}

fn parse_monitor(entry: &str) -> Option<anchan_platform::Monitor> {
    let mut f = entry.split(',').map(str::trim);
    let name = f.next()?.to_owned();
    let mut num = || f.next()?.parse::<i64>().ok();
    let (x, y, width, height) = (num()?, num()?, num()?, num()?);
    Some(anchan_platform::Monitor {
        name,
        x: i32::try_from(x).ok()?,
        y: i32::try_from(y).ok()?,
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        scale: 1.0,
    })
}

/// The real desktop backend.
#[cfg(unix)]
fn desktop_platform() -> Platform {
    anchan_platform_linux::platform()
}

// Windows and macOS get their backends in M6; until then a fixture keeps the binary usable.
#[cfg(not(unix))]
fn desktop_platform() -> Platform {
    Platform::default()
}

/// Runs a shortcut line: forward it, or become primary and run it (with the UI, or headless
/// with `--screen`).
pub fn launch(launch: &Launch, screen: Option<&Path>, out: &mut dyn Write) -> Result<u8, Usage> {
    let dirs = dirs()?;
    let mut fresh = || -> Result<Box<dyn Instance>, Error> {
        let single = Single::from_env(dirs.data_dir()).map_err(|Usage(m)| Error::bad_params(m))?;
        Ok(Box::new(single))
    };
    let instance = match settle(launch, &mut fresh) {
        Ok(Settled::Forwarded(envelope)) => return Ok(print_forwarded(out, &envelope)),
        Ok(Settled::Primary(instance)) => instance,
        Err(e) => {
            return Err(Usage(format!(
                "cannot reach the running Anchan: {}",
                e.message
            )));
        }
    };
    // A dev run of the UI over a fixture screen (docs/development.md, "Headless runs").
    let ui_screen = std::env::var_os(UI_SCREEN_ENV).map(std::path::PathBuf::from);
    let session = primary_session(&dirs, screen.or(ui_screen.as_deref()))?;
    match screen {
        Some(_) => Ok(headless(session, instance, launch, out)),
        None => ui(session, instance, launch, out),
    }
}

/// `anchan serve [--screen PNG]`: a primary with no window that runs forwarded requests until
/// `app.quit`. It prints one ready line first. A running Anchan makes it fail: there is never
/// a second primary.
pub fn serve(screen: Option<&Path>, out: &mut dyn Write) -> Result<u8, Usage> {
    let dirs = dirs()?;
    let mut instance = Single::from_env(dirs.data_dir())?;
    match instance.acquire() {
        Ok(Role::Primary) => {}
        Ok(Role::Secondary) => return Err(Usage("an Anchan is already running".to_owned())),
        Err(e) => return Err(cannot_start(e)),
    }
    let mut session = primary_session(&dirs, screen)?;
    let ready = Envelope::ok(json!({ "serving": true, "pid": std::process::id() }));
    if write_envelope(out, &ready).is_err() {
        return Ok(EXIT_FAILED);
    }
    serve_while(&mut session, &mut instance, |s| !s.quit_requested());
    Ok(EXIT_OK)
}

/// A headless primary: runs the command, prints its envelope, then serves forwarded requests
/// while the loupe it opened stays open (until a commit, finish or cancel), or `app.quit`.
fn headless(
    mut session: Session,
    mut instance: Box<dyn Instance>,
    launch: &Launch,
    out: &mut dyn Write,
) -> u8 {
    let envelope = session.execute_envelope(&launch.id, launch.params.clone());
    let code = if envelope.is_ok() {
        EXIT_OK
    } else {
        EXIT_FAILED
    };
    if write_envelope(out, &envelope).is_err() {
        return EXIT_FAILED;
    }
    serve_while(&mut session, instance.as_mut(), |s| {
        s.loupe().is_some() && !s.quit_requested()
    });
    code
}

/// Answers forwarded requests while `open` holds. Uses `take_requests` with a short wait so
/// it works over any `Instance`.
fn serve_while(
    session: &mut Session,
    instance: &mut dyn Instance,
    open: impl Fn(&Session) -> bool,
) {
    while open(session) {
        let requests = instance.take_requests();
        if requests.is_empty() {
            std::thread::park_timeout(POLL);
        }
        for incoming in requests {
            answer(session, incoming);
        }
    }
}

/// A forwarded request's params as JSON; text that does not parse becomes `null`, which
/// `execute` refuses.
fn params_of(request: &InstanceRequest) -> Value {
    serde_json::from_str(&request.params).unwrap_or(Value::Null)
}

/// Runs one forwarded request on the session and sends its envelope back.
pub fn answer(session: &mut Session, incoming: Incoming) {
    let params = params_of(&incoming.request);
    let envelope = session.execute_envelope(&incoming.request.id, params);
    incoming.reply(envelope_text(&envelope));
}

/// The UI primary: runs the command once, then runs the UI until the last window closes,
/// answering forwarded requests each frame.
fn ui(
    session: Session,
    instance: Box<dyn Instance>,
    launch: &Launch,
    out: &mut dyn Write,
) -> Result<u8, Usage> {
    let (app, options) = match prepare_ui(session, launch, out)? {
        Prepared::Ui(ui) => *ui,
        Prepared::Exit(code) => return Ok(code),
    };
    let host = Host { app, instance };
    match anchan_ui::eframe::run_native("Anchan", options, Box::new(move |_cc| Ok(Box::new(host))))
    {
        Ok(()) => Ok(EXIT_OK),
        Err(e) => Err(Usage(format!("cannot open a window: {e}"))),
    }
}

/// What a new UI primary does after its launch command ran.
enum Prepared {
    /// Run the UI: the app and its window options.
    Ui(Box<(anchan_ui::AnchanApp, anchan_ui::eframe::NativeOptions)>),
    /// Exit with this code and start no UI: the command failed (its envelope is printed),
    /// or it opened no window (a capture that only copied or saved).
    Exit(u8),
}

/// Makes a new UI primary's app and window options, running the launch command exactly once:
/// before the UI when it opens what it needs itself (a capture, so no Anchan window is in the
/// shot), else right after its window is made. The root viewport starts as the window the
/// command opened (`AnchanApp::native_options`), so no other window is ever mapped.
fn prepare_ui(
    mut session: Session,
    launch: &Launch,
    out: &mut dyn Write,
) -> Result<Prepared, Usage> {
    let Some(tool) = launch.opens else {
        // The UI attaches right after, so the windows the command asks for are kept.
        session.set_has_window(true);
        let envelope = session.execute_envelope(&launch.id, launch.params.clone());
        if !envelope.is_ok() {
            let _ = write_envelope(out, &envelope);
            return Ok(Prepared::Exit(EXIT_FAILED));
        }
        let main = main_window(&session.take_window_requests());
        let mut app =
            anchan_ui::AnchanApp::new(session, main.unwrap_or(Tool::Pick)).map_err(cannot_start)?;
        if main.is_none() {
            // Only what the command opened (the loupe, the area selector), or nothing at all.
            app.close(anchan_ui::Window::Main);
        }
        if !app.has_open_window() {
            let _ = write_envelope(out, &envelope);
            return Ok(Prepared::Exit(EXIT_OK));
        }
        let options = app.native_options();
        return Ok(Prepared::Ui(Box::new((app, options))));
    };
    // The window is already open; run the command in it (an `app.open` too, so a new primary
    // goes through `Session::execute` exactly as a forwarded launch does).
    let mut app = anchan_ui::AnchanApp::new(session, tool).map_err(cannot_start)?;
    if let anchan_ui::Run::Failed(e) = app.run(&launch.id, launch.params.clone()) {
        let _ = write_envelope(out, &Envelope::err(e, Vec::new()));
        return Ok(Prepared::Exit(EXIT_FAILED));
    }
    let options = app.native_options();
    Ok(Prepared::Ui(Box::new((app, options))))
}

/// The main window a command asked a new UI primary for (`snap.capture` opens the Snap
/// editor), if any. The UI starts with it shown; the other requests are for a running UI.
fn main_window(requests: &[WindowRequest]) -> Option<Tool> {
    requests.iter().rev().find_map(|request| match request {
        WindowRequest::OpenTool {
            tool: tool @ (Tool::Snap | Tool::Pick),
        } => Some(*tool),
        _ => None,
    })
}

/// The eframe app of a UI primary: [`anchan_ui::AnchanApp`] plus the forwarded requests.
struct Host {
    app: anchan_ui::AnchanApp,
    instance: Box<dyn Instance>,
}

impl anchan_ui::eframe::App for Host {
    fn logic(&mut self, ctx: &anchan_ui::egui::Context, frame: &mut anchan_ui::eframe::Frame) {
        for incoming in self.instance.take_requests() {
            let params = params_of(&incoming.request);
            let envelope = ui_answer(&mut self.app, &incoming.request.id, params);
            incoming.reply(envelope_text(&envelope));
            ctx.request_repaint();
        }
        // Forwarded requests arrive off the UI thread; look again soon even when idle.
        ctx.request_repaint_after(POLL);
        self.app.logic(ctx, frame);
    }

    /// The app's own clear color (transparent), not eframe's default dark gray, which would
    /// show through the rounded corners and the ruler's translucent surface.
    fn clear_color(&self, visuals: &anchan_ui::egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }

    fn ui(&mut self, ui: &mut anchan_ui::egui::Ui, frame: &mut anchan_ui::eframe::Frame) {
        self.app.ui(ui, frame);
    }
}

/// Runs a forwarded request in a running UI. A file opened in Snap (`anchan snap --open`) also
/// shows the Snap window, as it does in a new primary.
fn ui_answer(app: &mut anchan_ui::AnchanApp, id: &str, params: Value) -> Envelope {
    let run = app.run(id, params);
    if id == "snap.open" && matches!(run, anchan_ui::Run::Done(_)) {
        let _ = app.run("app.open", json!({ "tool": Tool::Snap }));
    }
    ui_envelope(run, id)
}

/// The envelope for a request the UI ran. A command that can block on the desktop is queued
/// for the next frame (`Dispatcher::pump`), so its answer is `{ "queued": id }`; its failure,
/// if any, shows as a toast in the running Anchan.
fn ui_envelope(run: anchan_ui::Run, id: &str) -> Envelope {
    match run {
        anchan_ui::Run::Done(value) => Envelope::ok(value),
        anchan_ui::Run::Failed(error) => Envelope::err(error, Vec::new()),
        anchan_ui::Run::Started(_) => Envelope::ok(json!({ "queued": id })),
    }
}

/// Prints a forwarded envelope line. Exit code `0` when it is ok, `1` otherwise.
fn print_forwarded(out: &mut dyn Write, envelope: &str) -> u8 {
    let ok = serde_json::from_str::<Value>(envelope)
        .ok()
        .and_then(|v| v.get("ok").and_then(Value::as_bool))
        .unwrap_or(false);
    let printed = writeln!(out, "{}", envelope.trim_end()).and_then(|()| out.flush());
    match printed {
        Ok(()) if ok => EXIT_OK,
        _ => EXIT_FAILED,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// An instance with a scripted role and forward answer.
    struct Scripted {
        role: Role,
        forward: Result<String, Error>,
    }

    impl Instance for Scripted {
        fn acquire(&mut self) -> Result<Role, Error> {
            Ok(self.role)
        }
        fn forward(&mut self, _: InstanceRequest) -> Result<String, Error> {
            self.forward.clone()
        }
        fn take_requests(&mut self) -> Vec<Incoming> {
            Vec::new()
        }
    }

    #[test]
    fn the_host_keeps_the_app_clear_color() {
        use anchan_ui::eframe::App;
        let app = anchan_ui::AnchanApp::new(Session::new().unwrap(), Tool::Pick).unwrap();
        let host = Host {
            app,
            instance: Box::new(Scripted {
                role: Role::Primary,
                forward: Ok(String::new()),
            }),
        };
        let visuals = anchan_ui::egui::Visuals::dark();
        assert_eq!(host.clear_color(&visuals), [0.0; 4], "transparent");
    }

    fn settle_with(script: Vec<Scripted>) -> (Result<Settled, Error>, usize) {
        let mut script: VecDeque<Scripted> = script.into();
        let mut made = 0;
        let mut fresh = || -> Result<Box<dyn Instance>, Error> {
            made += 1;
            script
                .pop_front()
                .map(|s| Box::new(s) as Box<dyn Instance>)
                .ok_or_else(|| Error::internal("no more instances"))
        };
        let result = settle(&Launch::command("pick.loupe.open", json!({})), &mut fresh);
        (result, made)
    }

    fn secondary(forward: Result<String, Error>) -> Scripted {
        Scripted {
            role: Role::Secondary,
            forward,
        }
    }

    fn primary() -> Scripted {
        Scripted {
            role: Role::Primary,
            forward: Err(Error::internal("a primary does not forward")),
        }
    }

    fn gone() -> Error {
        Error::new(ErrorCode::Io, "the running Anchan did not answer")
    }

    #[test]
    fn a_secondary_forwards_and_prints_the_primary_envelope() {
        let (result, made) = settle_with(vec![secondary(Ok("{\"ok\":true}".to_owned()))]);
        assert!(matches!(result, Ok(Settled::Forwarded(e)) if e == "{\"ok\":true}"));
        assert_eq!(made, 1);
    }

    #[test]
    fn a_forward_to_a_dead_primary_settles_again_and_becomes_primary() {
        let (result, made) = settle_with(vec![secondary(Err(gone())), primary()]);
        assert!(matches!(result, Ok(Settled::Primary(_))));
        assert_eq!(made, 2);
    }

    #[test]
    fn a_live_primary_that_does_not_answer_is_reported_not_raced() {
        let (result, made) = settle_with(vec![
            secondary(Err(gone())),
            secondary(Err(gone())),
            primary(),
        ]);
        assert!(matches!(result, Err(e) if e.code == ErrorCode::Io));
        assert_eq!(
            made, 2,
            "it never makes a third instance that could become primary"
        );
    }

    #[test]
    fn other_forward_errors_are_not_retried() {
        let (result, made) = settle_with(vec![secondary(Err(Error::bad_params("no"))), primary()]);
        assert!(matches!(result, Err(e) if e.code == ErrorCode::BadParams));
        assert_eq!(made, 1);
    }

    #[test]
    fn forwarded_envelopes_set_the_exit_code() {
        let mut out = Vec::new();
        assert_eq!(
            print_forwarded(&mut out, "{\"ok\":true,\"result\":1}\n"),
            EXIT_OK
        );
        assert_eq!(print_forwarded(&mut out, "{\"ok\":false}"), EXIT_FAILED);
        assert_eq!(print_forwarded(&mut out, "not json"), EXIT_FAILED);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"ok\":true,\"result\":1}\n{\"ok\":false}\nnot json\n"
        );
    }

    #[test]
    fn ui_answers_say_when_a_command_was_queued() {
        let done = ui_envelope(anchan_ui::Run::Done(json!({"x": 1})), "a.b");
        assert_eq!(
            serde_json::to_value(&done).unwrap(),
            json!({"ok": true, "result": {"x": 1}})
        );
        let failed = ui_envelope(anchan_ui::Run::Failed(Error::bad_params("no")), "a.b");
        assert!(!failed.is_ok());
        let queued = ui_envelope(anchan_ui::Run::Started(ticket()), "pick.loupe.open");
        assert_eq!(
            serde_json::to_value(&queued).unwrap(),
            json!({"ok": true, "result": {"queued": "pick.loupe.open"}})
        );
    }

    /// A ticket, as the dispatcher hands out for a queued command.
    fn ticket() -> anchan_ui::Ticket {
        let mut dispatch = anchan_ui::Dispatcher::new();
        let mut session = Session::new().unwrap();
        match dispatch.run(&mut session, "pick.loupe.open", json!({})) {
            anchan_ui::Run::Started(ticket) => ticket,
            other => panic!("pick.loupe.open should queue: {other:?}"),
        }
    }

    #[test]
    fn a_new_ui_primary_starts_with_the_main_window_a_command_asked_for() {
        assert_eq!(main_window(&[]), None);
        let toast = WindowRequest::Toast {
            message: "hi".to_owned(),
        };
        assert_eq!(main_window(std::slice::from_ref(&toast)), None);
        let ruler = WindowRequest::OpenTool { tool: Tool::Ruler };
        assert_eq!(main_window(&[ruler]), None);
        let snap = WindowRequest::OpenTool { tool: Tool::Snap };
        assert_eq!(main_window(&[toast, snap]), Some(Tool::Snap));
    }

    /// The app and options of a launch that starts the UI.
    fn ui_of(
        prepared: Result<Prepared, Usage>,
    ) -> (anchan_ui::AnchanApp, anchan_ui::eframe::NativeOptions) {
        match prepared {
            Ok(Prepared::Ui(ui)) => *ui,
            Ok(Prepared::Exit(code)) => panic!("the launch exited with {code}"),
            Err(Usage(e)) => panic!("{e}"),
        }
    }

    #[test]
    fn a_new_ui_primary_for_the_mini_picker_starts_the_main_window_mini() {
        let launch = Launch::open_in(Tool::Pick, Mode::Mini);
        let mut out = Vec::new();
        let (app, options) = ui_of(prepare_ui(fixture_session(1), &launch, &mut out));
        assert_eq!(app.main_tool(), Some(Tool::Pick));
        assert_eq!(app.session().mode(Tool::Pick), Mode::Mini);
        assert_eq!(app.root_window(), anchan_ui::Window::Main);
        assert_eq!(options.viewport.title.as_deref(), Some("Pick"));
        assert_eq!(options.viewport.inner_size, Some(anchan_ui::mini::SIZE));
        assert_eq!(options.viewport.resizable, Some(false));
        assert_ne!(options.viewport.visible, Some(false));
    }

    #[test]
    fn a_new_ui_primary_for_the_eyedropper_makes_the_loupe_the_root_window() {
        let launch = Launch::command("pick.loupe.open", json!({}));
        let mut out = Vec::new();
        let (app, options) = ui_of(prepare_ui(fixture_session(4), &launch, &mut out));
        assert!(app.is_open(anchan_ui::Window::Loupe));
        assert_eq!(app.main_tool(), None);
        assert_eq!(app.root_window(), anchan_ui::Window::Loupe);
        assert_eq!(options.viewport.fullscreen, Some(true));
        assert_ne!(options.viewport.visible, Some(false));
    }

    #[test]
    fn a_capture_that_opens_no_window_exits_without_a_ui() {
        let mut session = fixture_session(2);
        let off = json!({"key": "snap.after_capture.open_editor", "value": false});
        assert!(session.execute_envelope("settings.set", off).is_ok());
        let launch = Launch::command("snap.capture", json!({"mode": "window"}));
        let mut out = Vec::new();
        assert!(matches!(
            prepare_ui(session, &launch, &mut out),
            Ok(Prepared::Exit(EXIT_OK))
        ));
        let printed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(printed["ok"], true, "the capture's envelope is printed");
    }

    /// A session over a fixture screen of `width` x 1 white pixels.
    fn fixture_session(width: u32) -> Session {
        let screen = anchan_platform::RgbaImage::new(width, 1, vec![255; 4 * width as usize]);
        Session::new()
            .unwrap()
            .with_platform(Platform::fixture(&Fixture::with_screen(screen.unwrap())))
    }

    #[test]
    fn a_new_ui_primary_runs_a_capture_once_and_starts_in_the_snap_editor() {
        let launch = Launch::command("snap.capture", json!({"mode": "window"}));
        let mut out = Vec::new();
        let (mut app, options) = ui_of(prepare_ui(fixture_session(2), &launch, &mut out));
        assert!(out.is_empty());
        assert_eq!(app.main_tool(), Some(Tool::Snap));
        assert_eq!(app.root_window(), anchan_ui::Window::Main);
        assert_eq!(options.viewport.title.as_deref(), Some("Anchan"));
        assert_ne!(options.viewport.visible, Some(false));
        // Nothing runs or waits in the UI: a second capture would be queued for its first frame.
        assert_eq!(app.dispatcher().sent().count(), 0);
        assert_eq!(app.dispatcher().busy(), None);
        // One capture is one undo step: undoing it leaves no document.
        assert!(matches!(
            app.run("snap.undo", json!({})),
            anchan_ui::Run::Done(_)
        ));
        assert_eq!(app.session().snap().to_json()["open"], false);
    }

    #[test]
    fn a_new_ui_primary_for_an_area_or_screen_capture_starts_with_the_selector() {
        for mode in ["area", "screen"] {
            let launch = Launch::command("snap.capture", json!({ "mode": mode }));
            let mut out = Vec::new();
            let (app, options) = ui_of(prepare_ui(fixture_session(2), &launch, &mut out));
            assert!(out.is_empty(), "{mode}");
            assert!(app.is_open(anchan_ui::Window::Select), "{mode}");
            assert_eq!(
                app.main_tool(),
                None,
                "the editor opens after the selection"
            );
            assert_eq!(app.root_window(), anchan_ui::Window::Select);
            assert_eq!(options.viewport.fullscreen, Some(true));
            assert_eq!(options.viewport.title.as_deref(), Some("Select area"));
            assert_eq!(app.session().snap().to_json()["open"], false);
        }
    }

    #[test]
    fn a_new_ui_primary_reports_a_failed_command_and_starts_nothing() {
        let launch = Launch::in_window(Tool::Snap, "snap.open", json!({"path": "/nope/M3.21.png"}));
        let mut out = Vec::new();
        assert!(matches!(
            prepare_ui(fixture_session(1), &launch, &mut out),
            Ok(Prepared::Exit(EXIT_FAILED))
        ));
        let printed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(printed["ok"], false);
    }

    #[test]
    fn a_running_ui_shows_snap_for_a_forwarded_open() {
        let dir = anchan_fs::testing::TempDir::new("M3.21-ui-open").unwrap();
        let path = dir.path().join("shot.png");
        let png = anchan_platform::RgbaImage::new(1, 1, vec![9, 9, 9, 255]).unwrap();
        std::fs::write(&path, png.to_png().unwrap()).unwrap();
        let mut app = anchan_ui::AnchanApp::new(fixture_session(1), Tool::Pick).unwrap();
        let missing = ui_answer(&mut app, "snap.open", json!({"path": "/nope/M3.21.png"}));
        assert!(!missing.is_ok());
        assert_eq!(app.session().pending_window_requests(), 0);
        let opened = ui_answer(&mut app, "snap.open", json!({"path": path}));
        assert!(opened.is_ok());
        // The next frame acts on it and shows the Snap window.
        assert_eq!(app.session().pending_window_requests(), 1);
    }

    #[test]
    fn a_new_ui_primary_shows_only_the_ruler_in_the_orientation_given() {
        let launch = Launch::in_window(
            Tool::Ruler,
            "ruler.show",
            json!({"orientation": "vertical"}),
        );
        let mut out = Vec::new();
        let (mut app, options) = ui_of(prepare_ui(fixture_session(1), &launch, &mut out));
        assert!(out.is_empty());
        assert!(app.is_open(anchan_ui::Window::Ruler));
        assert_eq!(app.main_tool(), None);
        // The root viewport is the ruler itself, so no main window is ever mapped.
        assert_eq!(app.root_window(), anchan_ui::Window::Ruler);
        assert_eq!(options.viewport.title.as_deref(), Some("Ruler"));
        assert_eq!(options.viewport.transparent, Some(true));
        assert_ne!(options.viewport.visible, Some(false));
        assert_eq!(app.session().pending_window_requests(), 1);
        let ruler = app.run("settings.get", json!({"key": "ruler.orientation"}));
        assert!(
            matches!(&ruler, anchan_ui::Run::Done(v) if v["value"] == "vertical"),
            "{ruler:?}"
        );
        // A forwarded `anchan ruler` in the running UI raises the ruler again.
        let raised = ui_answer(&mut app, "ruler.show", json!({}));
        assert!(raised.is_ok());
        assert_eq!(app.session().pending_window_requests(), 2);
    }

    #[test]
    fn answer_runs_a_forwarded_request_on_the_session() {
        let mut session = Session::new().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let request = InstanceRequest {
            id: "app.about".to_owned(),
            params: "{}".to_owned(),
        };
        answer(&mut session, Incoming::new(request, tx));
        let reply: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        assert_eq!(reply["result"]["name"], "Anchan");
    }

    #[test]
    fn dev_monitors_parse_and_skip_bad_entries() {
        let m = parse_monitor("Meta-1, 1280, -10, 600, 900").unwrap();
        assert_eq!(
            (m.name.as_str(), m.x, m.y, m.width, m.height),
            ("Meta-1", 1280, -10, 600, 900)
        );
        for bad in [
            "",
            "Meta-0",
            "Meta-0,0,0,1280",
            "Meta-0,0,0,-5,800",
            "Meta-0,a,0,1,1",
        ] {
            assert!(parse_monitor(bad).is_none(), "{bad}");
        }
    }
}
