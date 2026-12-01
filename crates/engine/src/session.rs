//! The [`Session`] and its execute contract (docs/architecture.md §3).

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde_json::{Map, Value};
use shade_core::{Clock, Error, ErrorCode, ManualClock};
use shade_platform::{NativeWindow, Platform};

use crate::config::Config;
use crate::envelope::Envelope;
use crate::history::{self, Change, Undo};
use crate::loupe::Loupe;
use crate::pick::PickState;
use crate::preview::{Preview, PreviewCache};
use crate::registry::Registry;
use crate::ruler::{RulerBlur, RulerDrag, RulerShape};
use crate::select::Selection;
use crate::settings::{Settings, SettingsMut};
use crate::snap::SnapState;
use crate::spec::{CmdError, Effect, Needs};
use crate::view::{Outbox, WindowRequest};

/// One running Shade: the registry plus all state commands read and change.
///
/// Later stories add their state here as private fields with an accessor each (undo history,
/// settings, the palette store, a platform handle). Commands reach that state through
/// `&Session` / `&mut Session`, never through globals.
#[derive(Debug)]
pub struct Session {
    registry: Registry,
    has_window: bool,
    quit_requested: bool,
    platform: Platform,
    undo: Undo,
    config: Config,
    pick: PickState,
    loupe: Option<Loupe>,
    selection: Option<Selection>,
    snap: SnapState,
    preview: PreviewCache,
    save_dir: Option<std::path::PathBuf>,
    clock: SharedClock,
    outbox: Outbox,
    ruler: RulerDrag,
    ruler_blur: RulerBlur,
}

/// The session's clock. Its Debug view names no time, so a session's Debug output only
/// changes when its state does.
#[derive(Clone)]
struct SharedClock(Arc<dyn Clock>);

impl fmt::Debug for SharedClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clock")
    }
}

impl Session {
    /// A headless session with the built-in commands.
    pub fn new() -> Result<Session, Error> {
        Ok(Session::with_registry(Registry::builtin()?))
    }

    /// A headless session over a given registry (tests and tools).
    pub fn with_registry(registry: Registry) -> Session {
        Session {
            registry,
            has_window: false,
            quit_requested: false,
            platform: Platform::default(),
            undo: Undo::new(),
            config: Config::in_memory(),
            pick: PickState::default(),
            loupe: None,
            selection: None,
            snap: SnapState::default(),
            preview: PreviewCache::default(),
            save_dir: None,
            clock: SharedClock(Arc::new(ManualClock::default())),
            outbox: Outbox::default(),
            ruler: RulerDrag::default(),
            ruler_blur: RulerBlur::default(),
        }
    }

    /// Replaces the clock, such as `Arc::new(SystemClock)` in a real surface. A new session
    /// starts on a [`ManualClock`] at the Unix epoch, so a capture delay in a test or a
    /// headless fixture run takes no real time.
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Session {
        self.clock = SharedClock(clock);
        self
    }

    /// The clock commands read the time from and wait on.
    pub fn clock(&self) -> Arc<dyn Clock> {
        Arc::clone(&self.clock.0)
    }

    /// Replaces the desktop services, such as a fixture with a screen or a real backend. A
    /// new session starts on a [`Platform::default`] fixture with no screen.
    pub fn with_platform(mut self, platform: Platform) -> Session {
        self.platform = platform;
        self
    }

    /// The desktop services: screen, eyedropper, clipboard, shortcuts, tray, notifications.
    pub fn platform(&mut self) -> &mut Platform {
        &mut self.platform
    }

    /// Replaces the config store (settings and palettes), such as
    /// [`Config::open_in`] on the user's dirs. A new session starts on [`Config::in_memory`], so
    /// tests never touch the real config dir.
    pub fn with_config(mut self, config: Config) -> Session {
        self.config = config;
        self
    }

    /// The config store behind settings and palettes.
    pub fn config(&self) -> &Config {
        &self.config
    }

    pub(crate) fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }

    /// The settings. Change them only through the `settings.*` commands.
    pub fn settings(&self) -> Settings<'_> {
        Settings::of(&self.config)
    }

    pub(crate) fn settings_mut(&mut self) -> SettingsMut<'_> {
        SettingsMut::of(self.config_mut())
    }

    /// The Pick color: current color, model and "Was". Change it only through `pick.*`.
    pub fn pick(&self) -> &PickState {
        &self.pick
    }

    pub(crate) fn pick_mut(&mut self) -> &mut PickState {
        &mut self.pick
    }

    /// The ruler resize drag in progress. The ruler's state itself is its `ruler.*` settings.
    pub(crate) fn ruler_mut(&mut self) -> &mut RulerDrag {
        &mut self.ruler
    }

    /// The ruler window's background blur, as last asked of the platform. The UI reads it to
    /// say when the blur is unavailable.
    pub fn ruler_blur(&self) -> &RulerBlur {
        &self.ruler_blur
    }

    /// Window plumbing for the UI, not a command: asks the platform for the blur `ruler.blur`
    /// wants behind `window`, which shows the ruler as `shape` (`None`: it shows another
    /// window, so any blur on it is dropped). It asks only when the region changed, never
    /// fails, and stops asking once the compositor said it cannot blur
    /// ([`RulerBlur::unavailable`]). The `ruler.blur` setting itself changes through
    /// `ruler.blur.set`.
    pub fn sync_ruler_blur(&mut self, window: &dyn NativeWindow, shape: Option<RulerShape>) {
        let on = self
            .settings()
            .get("ruler.blur")
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        self.ruler_blur.set_hosted(shape.is_some());
        if let Some(request) = self.ruler_blur.next(on, shape) {
            let result = self
                .platform
                .effects()
                .set_background_blur(window, request.as_deref());
            self.ruler_blur.answered(request, &result);
        }
    }

    /// Window plumbing for the UI, not a command: holds the ruler's blur off while the
    /// compositor moves the ruler window, and lets it back once the move ends. The next
    /// [`Session::sync_ruler_blur`] sends the change. A blur region cannot follow a window
    /// the compositor is moving (the app draws nothing during the move), and the compositor
    /// shows a stale, smeared blur until it is let go, so the ruler moves unblurred and the
    /// blur comes back where it lands. The `ruler.blur` setting is not changed.
    pub fn hold_ruler_blur(&mut self, held: bool) {
        self.ruler_blur.set_held(held);
    }

    /// The eyedropper's frozen screen while the loupe is open (`pick.loupe.*`). The UI draws
    /// the loupe from it.
    pub fn loupe(&self) -> Option<&Loupe> {
        self.loupe.as_ref()
    }

    pub(crate) fn loupe_mut(&mut self) -> &mut Option<Loupe> {
        &mut self.loupe
    }

    /// Snap's frozen screen while the area selector is open (`snap.capture` with a window,
    /// then `snap.select.*`). The UI draws the selector from it.
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }

    pub(crate) fn selection_mut(&mut self) -> &mut Option<Selection> {
        &mut self.selection
    }

    /// The Snap document, its path and dirty flag. Change it only through `snap.*`.
    pub fn snap(&self) -> &SnapState {
        &self.snap
    }

    pub(crate) fn snap_mut(&mut self) -> &mut SnapState {
        &mut self.snap
    }

    /// The last `snap.render` with `preview`: the stage's pixels, kept here so in-process
    /// callers skip the PNG (`crate::preview`).
    pub fn snap_preview(&self) -> Option<&Preview> {
        self.preview.shown()
    }

    /// The open document and the preview cache, borrowed together.
    pub(crate) fn snap_and_preview(&mut self) -> (&SnapState, &mut PreviewCache) {
        (&self.snap, &mut self.preview)
    }

    /// Sets where `snap.save` puts a document that has no file yet, such as
    /// `AppDirs::screenshots_dir`. A new session has none, so that save is `unsupported`.
    pub fn with_save_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Session {
        self.save_dir = Some(dir.into());
        self
    }

    /// Where `snap.save` puts a document that has no file yet, if set.
    pub fn save_dir(&self) -> Option<&std::path::Path> {
        self.save_dir.as_deref()
    }

    /// The commands this session runs.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Whether a UI window is attached. `Needs::Window` commands answer `unsupported` without
    /// one.
    pub fn has_window(&self) -> bool {
        self.has_window
    }

    /// Called by the UI when it attaches to (or detaches from) the session.
    pub fn set_has_window(&mut self, on: bool) {
        self.has_window = on;
    }

    /// Window requests commands pushed since the last call, oldest first. The UI calls this
    /// once per frame and acts on each (see [`crate::view`]).
    pub fn take_window_requests(&mut self) -> Vec<WindowRequest> {
        self.outbox.take()
    }

    /// How many window requests wait for the UI.
    pub fn pending_window_requests(&self) -> usize {
        self.outbox.len()
    }

    /// Queues a window request for the UI. Commands call this from `run`. Without a window
    /// there is no UI to act on it, so it is dropped.
    pub(crate) fn push_window_request(&mut self, request: WindowRequest) {
        if self.has_window {
            self.outbox.push(request);
        }
    }

    /// Whether `app.quit` has run. Surfaces check this after each command and shut down.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    pub(crate) fn request_quit(&mut self) {
        self.quit_requested = true;
    }

    /// The undo stacks (docs/architecture.md §3 History).
    pub fn undo(&self) -> &Undo {
        &self.undo
    }

    /// The undo stacks, to change the cap or clear a stack.
    pub fn undo_mut(&mut self) -> &mut Undo {
        &mut self.undo
    }

    /// Records one change the running command made. Commands with a history target call this
    /// from `run`; see [`history`]. A change recorded outside `execute` is dropped.
    pub fn record(&mut self, change: Box<dyn Change>) {
        self.undo.record(change);
    }

    /// Runs one command. This is the only way state changes. In order it:
    ///
    /// 1. looks up `id` (`unknown_command`, with nearest ids in the message);
    /// 2. validates `params` against the command's params struct (`bad_params`); `null` means
    ///    `{}`, and anything other than an object is rejected;
    /// 3. checks the session provides what the command needs (`unsupported`);
    /// 4. checks `enabled` (`disabled`);
    /// 5. for a `Destructive` command, requires `"confirm": true` (`needs_confirm`);
    /// 6. runs the command, then records its history on the `spec.history` stack.
    ///
    /// A panic in any of the command's callbacks (params check, `enabled`, `run`) becomes
    /// `internal` and never reaches the surface.
    pub fn execute(&mut self, id: &str, params: Value) -> Result<Value, CmdError> {
        match catch_unwind(AssertUnwindSafe(|| self.execute_steps(id, params))) {
            Ok(result) => result,
            Err(_) => {
                let mut message = format!("`{id}` panicked");
                if let Err(rb) = history::rollback_pending(self) {
                    message.push_str(&format!(
                        "; undoing its changes also failed: {}",
                        rb.message
                    ));
                }
                Err(Error::internal(message))
            }
        }
    }

    fn execute_steps(&mut self, id: &str, params: Value) -> Result<Value, CmdError> {
        let Some(spec) = self.registry.get(id) else {
            return Err(self.unknown(id));
        };

        let params = match params {
            Value::Null => Value::Object(Map::new()),
            Value::Object(map) => Value::Object(map),
            other => {
                return Err(Error::bad_params(format!(
                    "params for `{id}` must be a JSON object, got {}",
                    kind(&other)
                )));
            }
        };
        (spec.params.check)(&params)
            .map_err(|e| Error::bad_params(format!("`{id}`: {}", e.message)))?;

        if spec.needs == Needs::Window && !self.has_window {
            return Err(Error::new(
                ErrorCode::Unsupported,
                format!("`{id}` needs the Shade window, and this session has none"),
            ));
        }

        (spec.enabled)(self, &params).map_err(Error::from)?;

        if spec.effect == Effect::Destructive && params.get("confirm") != Some(&Value::Bool(true)) {
            return Err(Error::new(
                ErrorCode::NeedsConfirm,
                format!("`{id}` cannot be undone; pass \"confirm\": true to run it"),
            ));
        }

        history::run(self, spec, &params)
    }

    /// Runs one command and wraps the outcome in the JSON [`Envelope`] every surface prints.
    pub fn execute_envelope(&mut self, id: &str, params: Value) -> Envelope {
        match self.execute(id, params) {
            Ok(result) => Envelope::ok(result),
            Err(error) => {
                let suggestions = if error.code == ErrorCode::UnknownCommand {
                    self.registry
                        .suggest(id)
                        .into_iter()
                        .map(String::from)
                        .collect()
                } else {
                    Vec::new()
                };
                Envelope::err(error, suggestions)
            }
        }
    }

    fn unknown(&self, id: &str) -> Error {
        let near = self.registry.suggest(id);
        let mut message = format!("no command `{id}`");
        if !near.is_empty() {
            let list: Vec<String> = near.iter().map(|s| format!("`{s}`")).collect();
            message.push_str(&format!("; did you mean {}?", list.join(", ")));
        }
        Error::new(ErrorCode::UnknownCommand, message)
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{CommandSpec, Disabled, History, NoParams, ParamsSpec, always, parse};
    use schemars::JsonSchema;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct EchoParams {
        n: u32,
    }

    fn echo(_: &mut Session, p: &Value) -> Result<Value, CmdError> {
        let p: EchoParams = parse(p)?;
        Ok(json!({ "n": p.n }))
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct FailParams {
        code: ErrorCode,
    }

    fn fail(_: &mut Session, p: &Value) -> Result<Value, CmdError> {
        let p: FailParams = parse(p)?;
        Err(Error::new(p.code, "failed on purpose"))
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct WipeParams {
        #[serde(default)]
        #[allow(dead_code)]
        confirm: bool,
    }

    fn wipe(s: &mut Session, _: &Value) -> Result<Value, CmdError> {
        s.request_quit();
        Ok(json!("wiped"))
    }

    fn never(_: &Session, _: &Value) -> Result<(), Disabled> {
        Err(Disabled::new("nothing to do"))
    }

    fn only_small(_: &Session, p: &Value) -> Result<(), Disabled> {
        match p.get("n").and_then(Value::as_u64) {
            Some(n) if n < 10 => Ok(()),
            _ => Err(Disabled::new("n too big")),
        }
    }

    fn boom_enabled(_: &Session, _: &Value) -> Result<(), Disabled> {
        panic!("boom")
    }

    fn boom(_: &mut Session, _: &Value) -> Result<Value, CmdError> {
        panic!("boom")
    }

    fn ok(_: &mut Session, _: &Value) -> Result<Value, CmdError> {
        Ok(json!({}))
    }

    const fn base(id: &'static str) -> CommandSpec {
        CommandSpec {
            id,
            label: "x",
            menu: "",
            keys: &[],
            params: ParamsSpec::of::<NoParams>(),
            effect: Effect::Query,
            history: History::None,
            needs: Needs::Headless,
            enabled: always,
            run: ok,
        }
    }

    static SPECS: [CommandSpec; 8] = [
        CommandSpec {
            enabled: boom_enabled,
            ..base("test.boom_enabled")
        },
        CommandSpec {
            params: ParamsSpec::of::<EchoParams>(),
            enabled: only_small,
            run: echo,
            ..base("test.echo")
        },
        CommandSpec {
            params: ParamsSpec::of::<FailParams>(),
            run: fail,
            ..base("test.fail")
        },
        CommandSpec {
            enabled: never,
            ..base("test.off")
        },
        CommandSpec {
            params: ParamsSpec::of::<WipeParams>(),
            effect: Effect::Destructive,
            run: wipe,
            ..base("test.wipe")
        },
        CommandSpec {
            needs: Needs::Window,
            ..base("test.window")
        },
        CommandSpec {
            run: boom,
            ..base("test.boom")
        },
        CommandSpec {
            needs: Needs::Window,
            enabled: never,
            effect: Effect::Destructive,
            ..base("test.order")
        },
    ];

    fn session() -> Session {
        Session::with_registry(Registry::from_specs(&SPECS).unwrap())
    }

    fn code(r: Result<Value, CmdError>) -> ErrorCode {
        r.unwrap_err().code
    }

    #[test]
    fn step1_unknown_command_suggests_nearest() {
        let mut s = session();
        let err = s.execute("test.ecoh", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnknownCommand);
        assert!(err.message.contains("`test.echo`"), "{}", err.message);
        let err = s.execute("zzz.qqqqqqq", json!({})).unwrap_err();
        assert_eq!(err.message, "no command `zzz.qqqqqqq`");
    }

    #[test]
    fn step2_bad_params() {
        let mut s = session();
        assert_eq!(
            code(s.execute("test.echo", json!({}))),
            ErrorCode::BadParams
        );
        assert_eq!(
            code(s.execute("test.echo", json!({"n": -1}))),
            ErrorCode::BadParams
        );
        let unknown = s
            .execute("test.echo", json!({"n": 1, "extra": true}))
            .unwrap_err();
        assert_eq!(unknown.code, ErrorCode::BadParams);
        assert!(
            unknown.message.contains("unknown field"),
            "{}",
            unknown.message
        );
        for not_object in [json!([]), json!("x"), json!(1), json!(true)] {
            let err = s.execute("test.off", not_object).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams);
            assert!(err.message.contains("JSON object"), "{}", err.message);
        }
    }

    #[test]
    fn step2_null_means_empty_object() {
        let mut s = session();
        assert_eq!(
            s.execute("test.boom", Value::Null).unwrap_err().code,
            ErrorCode::Internal
        );
        assert!(s.execute("test.echo", Value::Null).is_err());
    }

    #[test]
    fn step3_window_commands_are_unsupported_headless() {
        let mut s = session();
        assert_eq!(
            code(s.execute("test.window", json!({}))),
            ErrorCode::Unsupported
        );
        s.set_has_window(true);
        assert!(s.has_window());
        assert_eq!(s.execute("test.window", json!({})).unwrap(), json!({}));
    }

    #[test]
    fn window_requests_queue_only_with_a_window() {
        use crate::view::{Tool, WindowRequest};
        let mut s = session();
        let toast = || WindowRequest::Toast {
            message: "hi".into(),
        };
        s.push_window_request(toast());
        assert_eq!(s.pending_window_requests(), 0);
        s.set_has_window(true);
        s.push_window_request(toast());
        s.push_window_request(WindowRequest::CloseTool { tool: Tool::Ruler });
        assert_eq!(
            s.take_window_requests(),
            [toast(), WindowRequest::CloseTool { tool: Tool::Ruler }]
        );
    }

    #[test]
    fn step4_disabled_sees_params() {
        let mut s = session();
        assert_eq!(code(s.execute("test.off", json!({}))), ErrorCode::Disabled);
        let err = s.execute("test.echo", json!({"n": 12})).unwrap_err();
        assert_eq!(
            (err.code, err.message.as_str()),
            (ErrorCode::Disabled, "n too big")
        );
        assert_eq!(
            s.execute("test.echo", json!({"n": 3})).unwrap(),
            json!({"n": 3})
        );
    }

    #[test]
    fn step5_destructive_needs_confirm() {
        let mut s = session();
        for params in [json!({}), json!({"confirm": false})] {
            assert_eq!(
                code(s.execute("test.wipe", params)),
                ErrorCode::NeedsConfirm
            );
            assert!(!s.quit_requested(), "ran without confirm");
        }
        assert_eq!(
            code(s.execute("test.wipe", json!({"confirm": "yes"}))),
            ErrorCode::BadParams
        );
        assert_eq!(
            s.execute("test.wipe", json!({"confirm": true})).unwrap(),
            json!("wiped")
        );
        assert!(s.quit_requested());
    }

    #[test]
    fn step6_run_errors_pass_through_with_every_code() {
        let mut s = session();
        for c in ErrorCode::ALL {
            let err = s.execute("test.fail", json!({ "code": c })).unwrap_err();
            assert_eq!(err.code, c);
            assert_eq!(err.message, "failed on purpose");
        }
    }

    #[test]
    fn step6_panic_becomes_internal() {
        let mut s = session();
        let err = s.execute("test.boom", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(err.message.contains("panicked"));
        let err = s.execute("test.boom_enabled", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        // The session still works afterwards.
        assert!(s.execute("test.echo", json!({"n": 1})).is_ok());
    }

    #[test]
    fn checks_run_in_contract_order() {
        let mut s = session();
        // Params before needs, needs before enabled, enabled before confirm.
        assert_eq!(
            code(s.execute("test.order", json!({"x": 1}))),
            ErrorCode::BadParams
        );
        assert_eq!(
            code(s.execute("test.order", json!({}))),
            ErrorCode::Unsupported
        );
        s.set_has_window(true);
        assert_eq!(
            code(s.execute("test.order", json!({}))),
            ErrorCode::Disabled
        );
    }

    #[test]
    fn envelope_carries_suggestions_only_for_unknown_commands() {
        let mut s = session();
        let env = serde_json::to_value(s.execute_envelope("test.ech", json!({}))).unwrap();
        assert_eq!(env["ok"], false);
        assert_eq!(env["error"]["code"], "unknown_command");
        assert_eq!(env["error"]["suggestions"], json!(["test.echo"]));
        let env = serde_json::to_value(s.execute_envelope("test.off", json!({}))).unwrap();
        assert_eq!(env["error"]["code"], "disabled");
        assert!(env["error"].get("suggestions").is_none());
        let env = serde_json::to_value(s.execute_envelope("test.echo", json!({"n": 2}))).unwrap();
        assert_eq!(env, json!({"ok": true, "result": {"n": 2}}));
    }
}
