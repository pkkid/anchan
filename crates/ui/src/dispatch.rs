//! The only path from the UI to [`Session::execute`].
//!
//! Every button, menu item, key and gesture calls [`Cx::run`] with a command id from
//! docs/commands.md. A failure becomes a toast (except `cancelled`: the user dismissed a
//! dialog and saw it happen). Commands that can block on a desktop dialog (`System` effect,
//! `Display` needs: portals, the eyedropper, the file chooser) are queued instead of run at
//! once: the UI shows a busy state for at least one frame, then [`Dispatcher::pump`] runs them,
//! and the caller collects the result with [`Cx::finished`].
//!
//! A toast can carry an Undo button ([`Cx::toast_undo`]): clicking it queues the undo command
//! it names, and the next [`Dispatcher::pump`] runs it.
//!
//! The queue is the seam for a background worker. Today the queued command runs on the UI
//! thread at the start of the next frame, because `Session` is not `Send` (its undo steps are
//! `Box<dyn Change>` without a `Send` bound). Once it is, `pump` hands the job to a worker and
//! nothing above this module changes.

use std::collections::{HashMap, VecDeque};

use anchan_core::ErrorCode;
use anchan_engine::{CmdError, Effect, Needs, Session};
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::{Icon, Toast, ToastEvent, Toasts};
use serde_json::{Value, json};

/// Commands that take a screenshot: no busy indicator is drawn while they are queued, or the
/// screenshot would show it.
pub const CAPTURES: &[&str] = &[
    "pick.eyedropper",
    "pick.loupe.open",
    "pick.sample",
    "snap.capture",
];

/// How many sent commands [`Dispatcher::sent`] keeps.
const SENT_KEPT: usize = 64;

/// How many finished results wait for collection before the oldest is dropped.
const FINISHED_KEPT: usize = 32;

/// Names a queued command, to collect its result with [`Cx::finished`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(u64);

/// What [`Cx::run`] did with a command.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    /// It ran and succeeded.
    Done(Value),
    /// It ran and failed; the failure is already on screen as a toast.
    Failed(CmdError),
    /// It can block, so it was queued; collect its result with [`Cx::finished`].
    Started(Ticket),
}

impl Run {
    /// The result, when the command ran and succeeded.
    pub fn ok(self) -> Option<Value> {
        match self {
            Run::Done(v) => Some(v),
            _ => None,
        }
    }
}

/// A queued command.
#[derive(Debug)]
struct Job {
    ticket: Ticket,
    id: String,
    params: Value,
    label: String,
    /// The busy state has been on screen for a frame.
    shown: bool,
}

/// Runs commands for one app, queues the blocking ones and keeps the toasts.
#[derive(Debug, Default)]
pub struct Dispatcher {
    toasts: Toasts,
    next_toast: u64,
    next_ticket: u64,
    queue: VecDeque<Job>,
    finished: HashMap<Ticket, Result<Value, CmdError>>,
    finished_order: VecDeque<Ticket>,
    sent: VecDeque<(String, Value)>,
    /// The undo command and title of each toast that shows an Undo button, by toast id.
    undo_toasts: HashMap<u64, (String, String)>,
    /// Undo commands clicked in a toast, run by the next [`Dispatcher::pump`].
    pending_undo: VecDeque<String>,
}

impl Dispatcher {
    /// An empty dispatcher.
    pub fn new() -> Dispatcher {
        Dispatcher::default()
    }

    /// Whether `id` can block on the desktop: a `System` command that needs a display. Unknown
    /// ids do not block (they fail at once with `unknown_command`).
    pub fn may_block(session: &Session, id: &str) -> bool {
        session
            .registry()
            .get(id)
            .is_some_and(|s| s.effect == Effect::System && s.needs == Needs::Display)
    }

    /// Runs `id` with `params`, or queues it when it [may block](Self::may_block).
    pub fn run(&mut self, session: &mut Session, id: &str, params: Value) -> Run {
        self.run_with(session, id, params, false)
    }

    /// Like [`Self::run`], but a `needs_confirm` failure shows no toast: the caller asks the
    /// user and runs the command again with `confirm`.
    pub fn run_asking(&mut self, session: &mut Session, id: &str, params: Value) -> Run {
        self.run_with(session, id, params, true)
    }

    fn run_with(&mut self, session: &mut Session, id: &str, params: Value, asking: bool) -> Run {
        self.note_sent(id, &params);
        if Dispatcher::may_block(session, id) {
            let ticket = Ticket(self.next_ticket);
            self.next_ticket += 1;
            let label = session
                .registry()
                .get(id)
                .map_or_else(|| id.to_string(), |s| s.label.to_string());
            self.queue.push_back(Job {
                ticket,
                id: id.to_string(),
                params,
                label,
                shown: false,
            });
            return Run::Started(ticket);
        }
        if session
            .registry()
            .get(id)
            .is_some_and(|s| s.effect != Effect::Query)
        {
            self.expire_undo(id);
        }
        match session.execute(id, params) {
            Ok(v) => Run::Done(v),
            Err(e) => {
                if !(asking && e.code == ErrorCode::NeedsConfirm) {
                    self.report(&e);
                }
                Run::Failed(e)
            }
        }
    }

    /// Runs a `Query` command for data to show. It never toasts: a screen that cannot read
    /// shows its empty state. Any other effect is refused with `internal`, so reads cannot
    /// change state by accident.
    pub fn query(
        &mut self,
        session: &mut Session,
        id: &str,
        params: Value,
    ) -> Result<Value, CmdError> {
        match session.registry().get(id) {
            Some(s) if s.effect == Effect::Query => session.execute(id, params),
            Some(_) => Err(CmdError::internal(format!("`{id}` is not a query"))),
            None => session.execute(id, params),
        }
    }

    /// Runs the queued command whose busy state has been shown. Call once per frame, before
    /// drawing. Returns true while commands are still queued (keep repainting).
    pub fn pump(&mut self, session: &mut Session) -> bool {
        while let Some(id) = self.pending_undo.pop_front() {
            let _ = self.run(session, &id, json!({}));
        }
        if let Some(job) = self.queue.front_mut() {
            if !job.shown {
                job.shown = true;
            } else if let Some(job) = self.queue.pop_front() {
                let result = session.execute(&job.id, job.params);
                if let Err(e) = &result {
                    self.report(e);
                }
                self.finished.insert(job.ticket, result);
                self.finished_order.push_back(job.ticket);
                while self.finished_order.len() > FINISHED_KEPT {
                    if let Some(old) = self.finished_order.pop_front() {
                        self.finished.remove(&old);
                    }
                }
            }
        }
        !self.queue.is_empty()
    }

    /// The label of the command being run, while one is queued.
    pub fn busy(&self) -> Option<&str> {
        self.queue.front().map(|j| j.label.as_str())
    }

    /// The busy label to show, while one is queued: none for a command that takes a
    /// screenshot ([`CAPTURES`]), which would catch the indicator in its own picture.
    pub fn busy_shown(&self) -> Option<&str> {
        self.queue
            .front()
            .filter(|j| !CAPTURES.contains(&j.id.as_str()))
            .map(|j| j.label.as_str())
    }

    /// The result of a queued command once it ran. Each result is handed out once.
    pub fn finished(&mut self, ticket: Ticket) -> Option<Result<Value, CmdError>> {
        let result = self.finished.remove(&ticket)?;
        self.finished_order.retain(|t| *t != ticket);
        Some(result)
    }

    /// A new toast id.
    fn next_toast_id(&mut self) -> u64 {
        let id = self.next_toast;
        self.next_toast += 1;
        id
    }

    /// Shows a message as a toast.
    pub fn toast(&mut self, message: impl Into<String>) {
        let id = self.next_toast_id();
        self.toasts.push(Toast::new(id, message));
    }

    /// Shows a confirmation as a toast led by `icon` ("Copied" with a check).
    pub fn toast_icon(&mut self, icon: Icon, message: impl Into<String>) {
        let id = self.next_toast_id();
        self.toasts.push(Toast::new(id, message).with_icon(icon));
    }

    /// Shows a message as a toast with an Undo button that runs `undo` (with `{}`), for an
    /// action that changed data.
    pub fn toast_undo(&mut self, message: impl Into<String>, undo: &str) {
        let id = self.next_toast_id();
        let message = message.into();
        self.undo_toasts
            .insert(id, (undo.to_string(), message.clone()));
        self.toasts.push(Toast::new(id, message).with_undo());
    }

    /// Takes the Undo button off toasts whose undo command shares `id`'s group (`palette.` for
    /// `palette.undo`): another change in that group, an undo included, means the toast's
    /// action is no longer the one its undo would reverse.
    fn expire_undo(&mut self, id: &str) {
        let group = |cmd: &str| cmd.split_once('.').map(|(g, _)| g.to_string());
        let Some(changed) = group(id) else {
            return;
        };
        let stale: Vec<u64> = self
            .undo_toasts
            .iter()
            .filter(|(_, (undo, _))| group(undo).as_ref() == Some(&changed))
            .map(|(toast, _)| *toast)
            .collect();
        for toast in stale {
            if let Some((_, title)) = self.undo_toasts.remove(&toast) {
                self.toasts.push(Toast::new(toast, title));
            }
        }
    }

    /// The toast queue.
    pub fn toasts(&self) -> &Toasts {
        &self.toasts
    }

    /// Shows the current toast over `ui`'s window.
    /// An Undo click queues the toast's undo command for the next [`Self::pump`].
    pub fn show_toasts(&mut self, tokens: &Tokens, ui: &egui::Ui) -> Option<ToastEvent> {
        let event = self.toasts.show(tokens, ui);
        match event {
            Some(ToastEvent::Undo(id)) => {
                if let Some((undo, _)) = self.undo_toasts.remove(&id) {
                    self.pending_undo.push_back(undo);
                }
            }
            Some(ToastEvent::Dismissed(id)) => {
                self.undo_toasts.remove(&id);
            }
            None => {}
        }
        event
    }

    /// The last commands sent, oldest first, with their params (tests and debugging).
    pub fn sent(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.sent.iter().map(|(id, p)| (id.as_str(), p))
    }

    fn note_sent(&mut self, id: &str, params: &Value) {
        self.sent.push_back((id.to_string(), params.clone()));
        while self.sent.len() > SENT_KEPT {
            self.sent.pop_front();
        }
    }

    /// Puts a failure on screen. A dismissed dialog is not news.
    fn report(&mut self, error: &CmdError) {
        if error.code != ErrorCode::Cancelled {
            self.toast(error.message.clone());
        }
    }
}

/// What a screen gets each frame: read access to the session, the dispatcher to run commands
/// through, and the tokens to draw with. There is no way to change the session except
/// [`Cx::run`].
pub struct Cx<'a> {
    session: &'a mut Session,
    dispatch: &'a mut Dispatcher,
    /// The tokens of this frame.
    pub tokens: Tokens,
}

impl<'a> Cx<'a> {
    /// A context over `session` and `dispatch`.
    pub fn new(session: &'a mut Session, dispatch: &'a mut Dispatcher, tokens: Tokens) -> Cx<'a> {
        Cx {
            session,
            dispatch,
            tokens,
        }
    }

    /// The session, read only.
    pub fn session(&self) -> &Session {
        self.session
    }

    /// Runs a command; see [`Dispatcher::run`].
    pub fn run(&mut self, id: &str, params: Value) -> Run {
        self.dispatch.run(self.session, id, params)
    }

    /// Runs a command that may answer `needs_confirm` without toasting it; see
    /// [`Dispatcher::run_asking`].
    pub fn run_asking(&mut self, id: &str, params: Value) -> Run {
        self.dispatch.run_asking(self.session, id, params)
    }

    /// Runs a `Query` command for data to show; see [`Dispatcher::query`].
    pub fn query(&mut self, id: &str, params: Value) -> Result<Value, CmdError> {
        self.dispatch.query(self.session, id, params)
    }

    /// The result of a queued command once it ran; see [`Dispatcher::finished`].
    pub fn finished(&mut self, ticket: Ticket) -> Option<Result<Value, CmdError>> {
        self.dispatch.finished(ticket)
    }

    /// The label of the command being run, while one is queued.
    pub fn busy(&self) -> Option<&str> {
        self.dispatch.busy()
    }

    /// The busy label to show ([`Dispatcher::busy_shown`]).
    pub fn busy_shown(&self) -> Option<&str> {
        self.dispatch.busy_shown()
    }

    /// Shows a message as a toast.
    pub fn toast(&mut self, message: impl Into<String>) {
        self.dispatch.toast(message);
    }

    /// Shows a confirmation toast led by `icon`; see [`Dispatcher::toast_icon`].
    pub fn toast_icon(&mut self, icon: Icon, message: impl Into<String>) {
        self.dispatch.toast_icon(icon, message);
    }

    /// Whether `id` can run now with no params, by its spec's `enabled` check.
    pub fn enabled(&self, id: &str) -> bool {
        self.session
            .registry()
            .get(id)
            .is_some_and(|spec| (spec.enabled)(self.session, &json!({})).is_ok())
    }

    /// Shows a toast with an Undo button that runs `undo`; see [`Dispatcher::toast_undo`].
    pub fn toast_undo(&mut self, message: impl Into<String>, undo: &str) {
        self.dispatch.toast_undo(message, undo);
    }
}
