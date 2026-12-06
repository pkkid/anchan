//! Undo history (docs/architecture.md §3 History).
//!
//! There is one undo stack per [`History`] target (`Doc`, `Pick`, `Palette`). A command whose
//! spec declares a target records what it changed by calling [`Session::record`] from `run`,
//! once per change, with a [`Change`] that can undo and redo itself. After `run` succeeds, the
//! engine commits everything the command recorded as one step on the command's stack.
//!
//! - **Coalescing.** If the params hold a string `coalesce` key equal to the key of the step on
//!   top of the stack, and nothing was undone or redone since that step was committed, the new
//!   changes join that step. A drag that sends 100 moves with the same key is one undo step.
//!   [`Undo::joins`] answers the same question before the commit.
//! - **Redo** is cleared by every new step.
//! - **Cap.** Each stack keeps at most [`Undo::cap`] steps and drops the oldest.
//! - **Failure.** If `run` fails or panics, the changes it recorded are undone, newest first,
//!   and nothing is committed; if that undo fails too, the command fails with `internal`. If
//!   an undo or redo fails or panics partway, what it applied is put back and the step stays.

use std::collections::VecDeque;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use anchan_core::Error;
use serde_json::Value;

use crate::session::Session;
use crate::spec::{CmdError, CommandSpec, Disabled, History};

/// The default number of steps each stack keeps.
pub const DEFAULT_CAP: usize = 200;

/// One recorded change: an inverse the engine can apply, and the forward change to apply again.
///
/// A command builds one in `run` after it changes session state, holding whatever it needs to
/// put that state back (an inverse operation, or before/after snapshots).
pub trait Change: fmt::Debug {
    /// Puts the session back as it was before the change.
    fn undo(&mut self, session: &mut Session) -> Result<(), CmdError>;
    /// Makes the change again, after an [`undo`](Change::undo).
    fn redo(&mut self, session: &mut Session) -> Result<(), CmdError>;
}

/// One undo step: the changes of one command, or of a run of coalesced commands.
#[derive(Debug)]
struct Step {
    key: Option<String>,
    changes: Vec<Box<dyn Change>>,
}

#[derive(Debug, Default)]
struct Stack {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// Whether the top undo step may take more coalesced changes. Undo and redo close it.
    open: bool,
}

/// Every undo stack of a session, plus the changes the running command has recorded so far.
pub struct Undo {
    stacks: [Stack; 3],
    cap: usize,
    pending: Vec<Box<dyn Change>>,
}

impl fmt::Debug for Undo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Undo")
            .field("cap", &self.cap)
            .field("doc", &self.undo_len(History::Doc))
            .field("pick", &self.undo_len(History::Pick))
            .field("palette", &self.undo_len(History::Palette))
            .finish_non_exhaustive()
    }
}

impl Default for Undo {
    fn default() -> Self {
        Undo::new()
    }
}

impl Undo {
    /// Empty stacks with the [`DEFAULT_CAP`].
    pub fn new() -> Undo {
        Undo {
            stacks: Default::default(),
            cap: DEFAULT_CAP,
            pending: Vec::new(),
        }
    }

    /// How many steps each stack keeps.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Sets the cap (at least 1) and drops the oldest steps that no longer fit.
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap.max(1);
        for stack in &mut self.stacks {
            while stack.undo.len() > self.cap {
                stack.undo.pop_front();
            }
            // The next step to redo is last; drop from the far end of the redo list.
            let extra = stack.redo.len().saturating_sub(self.cap);
            stack.redo.drain(..extra);
        }
    }

    /// Whether `target` has a step to undo. Always false for `History::None`.
    pub fn can_undo(&self, target: History) -> bool {
        self.undo_len(target) > 0
    }

    /// Whether `target` has a step to redo. Always false for `History::None`.
    pub fn can_redo(&self, target: History) -> bool {
        self.redo_len(target) > 0
    }

    /// The number of undo steps on `target`.
    pub fn undo_len(&self, target: History) -> usize {
        self.stack(target).map_or(0, |s| s.undo.len())
    }

    /// The number of redo steps on `target`.
    pub fn redo_len(&self, target: History) -> usize {
        self.stack(target).map_or(0, |s| s.redo.len())
    }

    /// Whether a change committed now on `target` with the `coalesce` key `key` would join the
    /// step on top of the stack: the key matches that step's key, and nothing was undone,
    /// redone or cleared since it was committed. Always false with no key, on an empty stack
    /// and for `History::None`. Commands that keep their own "start of the drag" state (Pick's
    /// "Was") ask this instead of comparing keys themselves.
    pub fn joins(&self, target: History, key: Option<&str>) -> bool {
        let Some(stack) = self.stack(target) else {
            return false;
        };
        match (key, stack.undo.back()) {
            (Some(k), Some(top)) => stack.open && top.key.as_deref() == Some(k),
            _ => false,
        }
    }

    /// Forgets every step on `target` (a new document, say).
    pub fn clear(&mut self, target: History) {
        if let Some(stack) = self.stack_mut(target) {
            *stack = Stack::default();
        }
    }

    fn stack(&self, target: History) -> Option<&Stack> {
        index(target).and_then(|i| self.stacks.get(i))
    }

    fn stack_mut(&mut self, target: History) -> Option<&mut Stack> {
        index(target).and_then(|i| self.stacks.get_mut(i))
    }

    pub(crate) fn record(&mut self, change: Box<dyn Change>) {
        self.pending.push(change);
    }

    fn take_pending(&mut self) -> Vec<Box<dyn Change>> {
        std::mem::take(&mut self.pending)
    }

    fn commit(&mut self, target: History, key: Option<String>, changes: Vec<Box<dyn Change>>) {
        let cap = self.cap;
        let joins = self.joins(target, key.as_deref());
        let Some(stack) = self.stack_mut(target) else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        stack.redo.clear();
        if joins && let Some(top) = stack.undo.back_mut() {
            top.changes.extend(changes);
            return;
        }
        stack.undo.push_back(Step { key, changes });
        while stack.undo.len() > cap {
            stack.undo.pop_front();
        }
        stack.open = true;
    }
}

fn index(target: History) -> Option<usize> {
    match target {
        History::Doc => Some(0),
        History::Pick => Some(1),
        History::Palette => Some(2),
        History::None => None,
    }
}

/// The coalesce key a command was sent with: the `coalesce` param, when it is a string.
fn coalesce_key(params: &Value) -> Option<String> {
    params.get("coalesce")?.as_str().map(str::to_owned)
}

/// Step 6 of the execute contract: runs the command and records its history.
pub(crate) fn run(
    session: &mut Session,
    spec: &CommandSpec,
    params: &Value,
) -> Result<Value, CmdError> {
    session.undo_mut().take_pending();
    let result = (spec.run)(session, params);
    let changes = session.undo_mut().take_pending();
    match &result {
        Ok(_) => {
            let key = coalesce_key(params);
            session.undo_mut().commit(spec.history, key, changes);
        }
        Err(err) => {
            if let Err(rb) = rollback(session, changes) {
                return Err(Error::internal(format!(
                    "{}; undoing its changes also failed: {}",
                    err.message, rb.message
                )));
            }
        }
    }
    result
}

/// Undoes changes a failed command recorded, newest first. Every change is tried; the first
/// failure is returned.
fn rollback(session: &mut Session, changes: Vec<Box<dyn Change>>) -> Result<(), CmdError> {
    let mut first = Ok(());
    for mut change in changes.into_iter().rev() {
        let r = step_once(change.as_mut(), session, Dir::Undo);
        if first.is_ok() {
            first = r;
        }
    }
    first
}

/// Rolls back whatever the command recorded before it panicked.
pub(crate) fn rollback_pending(session: &mut Session) -> Result<(), CmdError> {
    let changes = session.undo_mut().take_pending();
    rollback(session, changes)
}

/// Undoes the newest step on `target`. Returns false if there was none.
pub fn undo(session: &mut Session, target: History) -> Result<bool, CmdError> {
    apply(session, target, Dir::Undo)
}

/// Redoes the newest undone step on `target`. Returns false if there was none.
pub fn redo(session: &mut Session, target: History) -> Result<bool, CmdError> {
    apply(session, target, Dir::Redo)
}

#[derive(Clone, Copy)]
enum Dir {
    Undo,
    Redo,
}

/// Applies one change. A panic in the change becomes `internal`, so the caller still holds the
/// step and can put things back.
fn step_once(change: &mut dyn Change, session: &mut Session, dir: Dir) -> Result<(), CmdError> {
    let r = catch_unwind(AssertUnwindSafe(|| match dir {
        Dir::Undo => change.undo(session),
        Dir::Redo => change.redo(session),
    }));
    r.unwrap_or_else(|_| {
        let what = match dir {
            Dir::Undo => "undoing",
            Dir::Redo => "redoing",
        };
        Err(Error::internal(format!("a change panicked while {what}")))
    })
}

fn apply(session: &mut Session, target: History, dir: Dir) -> Result<bool, CmdError> {
    let popped = session.undo_mut().stack_mut(target).and_then(|s| {
        s.open = false;
        match dir {
            Dir::Undo => s.undo.pop_back(),
            Dir::Redo => s.redo.pop(),
        }
    });
    let Some(mut step) = popped else {
        return Ok(false);
    };

    // Undo runs the changes newest first; redo runs them in their original order.
    let order: Vec<usize> = match dir {
        Dir::Undo => (0..step.changes.len()).rev().collect(),
        Dir::Redo => (0..step.changes.len()).collect(),
    };
    let back = match dir {
        Dir::Undo => Dir::Redo,
        Dir::Redo => Dir::Undo,
    };
    for (done, &i) in order.iter().enumerate() {
        let Some(change) = step.changes.get_mut(i) else {
            continue;
        };
        if let Err(err) = step_once(change.as_mut(), session, dir) {
            // Put back what this step already applied, and the step where it was.
            let mut err = err;
            let mut put_back = Ok(());
            for &j in order.iter().take(done).rev() {
                if let Some(c) = step.changes.get_mut(j) {
                    let r = step_once(c.as_mut(), session, back);
                    if put_back.is_ok() {
                        put_back = r;
                    }
                }
            }
            if let Err(pb) = put_back {
                err = Error::internal(format!(
                    "{}; putting back the rest also failed: {}",
                    err.message, pb.message
                ));
            }
            if let Some(s) = session.undo_mut().stack_mut(target) {
                match dir {
                    Dir::Undo => s.undo.push_back(step),
                    Dir::Redo => s.redo.push(step),
                }
            }
            return Err(err);
        }
    }

    let cap = session.undo().cap;
    if let Some(s) = session.undo_mut().stack_mut(target) {
        match dir {
            Dir::Undo => s.redo.push(step),
            Dir::Redo => {
                s.undo.push_back(step);
                while s.undo.len() > cap {
                    s.undo.pop_front();
                }
            }
        }
    }
    Ok(true)
}

/// `run` for an area's undo command: `{ can_undo, can_redo }` after undoing one step.
pub(crate) fn undo_command(session: &mut Session, target: History) -> Result<Value, CmdError> {
    undo(session, target)?;
    Ok(state(session, target))
}

/// `run` for an area's redo command: `{ can_undo, can_redo }` after redoing one step.
pub(crate) fn redo_command(session: &mut Session, target: History) -> Result<Value, CmdError> {
    redo(session, target)?;
    Ok(state(session, target))
}

/// `enabled` for an area's undo command.
pub(crate) fn undo_enabled(session: &Session, target: History) -> Result<(), Disabled> {
    if session.undo().can_undo(target) {
        Ok(())
    } else {
        Err(Disabled::new("Nothing to undo"))
    }
}

/// `enabled` for an area's redo command.
pub(crate) fn redo_enabled(session: &Session, target: History) -> Result<(), Disabled> {
    if session.undo().can_redo(target) {
        Ok(())
    } else {
        Err(Disabled::new("Nothing to redo"))
    }
}

/// Defines an area's undo and redo command functions over the `$target` stack: `undo` and
/// `redo` (each answering `{ can_undo, can_redo }`) and their `enabled` checks `can_undo` and
/// `can_redo`.
macro_rules! undo_redo_commands {
    ($target:expr) => {
        fn undo(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
            $crate::history::undo_command(session, $target)
        }

        fn redo(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
            $crate::history::redo_command(session, $target)
        }

        fn can_undo(session: &Session, _: &Value) -> Result<(), Disabled> {
            $crate::history::undo_enabled(session, $target)
        }

        fn can_redo(session: &Session, _: &Value) -> Result<(), Disabled> {
            $crate::history::redo_enabled(session, $target)
        }
    };
}
pub(crate) use undo_redo_commands;

fn state(session: &Session, target: History) -> Value {
    serde_json::json!({
        "can_undo": session.undo().can_undo(target),
        "can_redo": session.undo().can_redo(target),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;
    use crate::spec::{Effect, NoParams, parse};
    use anchan_core::ErrorCode;
    use schemars::JsonSchema;
    use serde::Deserialize;
    use serde_json::json;
    use std::cell::{Cell, RefCell};

    // Test state lives in thread locals: each test runs on its own thread.
    thread_local! {
        static VALUE: Cell<i64> = const { Cell::new(0) };
        static OTHER: Cell<i64> = const { Cell::new(0) };
        static FAIL_UNDO: Cell<bool> = const { Cell::new(false) };
        static PANIC_UNDO: Cell<bool> = const { Cell::new(false) };
        static FAIL_REDO: Cell<bool> = const { Cell::new(false) };
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn value() -> i64 {
        VALUE.with(Cell::get)
    }

    #[derive(Debug)]
    struct SetValue {
        before: i64,
        after: i64,
    }

    impl Change for SetValue {
        fn undo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            if FAIL_UNDO.with(Cell::get) && self.before == 1 {
                return Err(Error::internal("undo failed"));
            }
            if PANIC_UNDO.with(Cell::get) && self.before == 1 {
                panic!("undo panicked");
            }
            VALUE.with(|v| v.set(self.before));
            Ok(())
        }
        fn redo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            if FAIL_REDO.with(Cell::get) && self.after == 3 {
                return Err(Error::internal("redo failed"));
            }
            VALUE.with(|v| v.set(self.after));
            Ok(())
        }
    }

    #[derive(Debug)]
    struct SetOther(i64, i64);

    impl Change for SetOther {
        fn undo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            OTHER.with(|v| v.set(self.0));
            Ok(())
        }
        fn redo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            OTHER.with(|v| v.set(self.1));
            Ok(())
        }
    }

    #[derive(Debug)]
    struct Logged(&'static str);

    impl Change for Logged {
        fn undo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            LOG.with(|l| l.borrow_mut().push(format!("undo {}", self.0)));
            Ok(())
        }
        fn redo(&mut self, _: &mut Session) -> Result<(), CmdError> {
            LOG.with(|l| l.borrow_mut().push(format!("redo {}", self.0)));
            Ok(())
        }
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct SetParams {
        value: i64,
        #[serde(default)]
        #[allow(dead_code)]
        coalesce: Option<String>,
        #[serde(default)]
        fail: bool,
    }

    fn set(s: &mut Session, p: &Value) -> Result<Value, CmdError> {
        let p: SetParams = parse(p)?;
        let before = value();
        VALUE.with(|v| v.set(p.value));
        s.record(Box::new(SetValue {
            before,
            after: p.value,
        }));
        if p.fail {
            return Err(Error::new(ErrorCode::Io, "failed after changing"));
        }
        Ok(json!({ "value": p.value }))
    }

    fn set_panics(s: &mut Session, p: &Value) -> Result<Value, CmdError> {
        let _ = set(s, &json!({ "value": p["value"] }));
        panic!("boom")
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct OtherParams {
        value: i64,
    }

    fn set_other(s: &mut Session, p: &Value) -> Result<Value, CmdError> {
        let p: OtherParams = parse(p)?;
        let before = OTHER.with(Cell::get);
        OTHER.with(|v| v.set(p.value));
        s.record(Box::new(SetOther(before, p.value)));
        Ok(json!({}))
    }

    fn two(s: &mut Session, _: &Value) -> Result<Value, CmdError> {
        s.record(Box::new(Logged("a")));
        s.record(Box::new(Logged("b")));
        Ok(json!({}))
    }

    fn undo_doc(s: &mut Session, _: &Value) -> Result<Value, CmdError> {
        undo(s, History::Doc).map(|done| json!(done))
    }

    fn can_undo_doc(s: &Session, _: &Value) -> Result<(), Disabled> {
        if s.undo().can_undo(History::Doc) {
            Ok(())
        } else {
            Err(Disabled::new("nothing to undo"))
        }
    }

    static SPECS: [CommandSpec; 6] = [
        CommandSpec::new::<SetParams>("test.set", "x", Effect::Write, set)
            .with_history(History::Doc),
        CommandSpec::new::<SetParams>("test.panic", "x", Effect::Write, set_panics)
            .with_history(History::Doc),
        CommandSpec::new::<OtherParams>("test.other", "x", Effect::Write, set_other)
            .with_history(History::Palette),
        CommandSpec::new::<SetParams>("test.untracked", "x", Effect::Write, set),
        CommandSpec::new::<NoParams>("test.two", "x", Effect::Write, two)
            .with_history(History::Doc),
        CommandSpec::new::<NoParams>("test.undo", "x", Effect::Write, undo_doc)
            .with_enabled(can_undo_doc),
    ];

    fn session() -> Session {
        Session::with_registry(Registry::from_specs(&SPECS).unwrap())
    }

    fn set_to(s: &mut Session, v: i64) {
        s.execute("test.set", json!({ "value": v })).unwrap();
    }

    fn drag_to(s: &mut Session, v: i64, key: &str) {
        s.execute("test.set", json!({ "value": v, "coalesce": key }))
            .unwrap();
    }

    #[test]
    fn undo_and_redo_run_in_order() {
        let mut s = session();
        for v in 1..=3 {
            set_to(&mut s, v);
        }
        assert_eq!(s.undo().undo_len(History::Doc), 3);
        let mut seen = Vec::new();
        while undo(&mut s, History::Doc).unwrap() {
            seen.push(value());
        }
        assert_eq!(seen, [2, 1, 0]);
        assert!(!s.undo().can_undo(History::Doc));
        let mut seen = Vec::new();
        while redo(&mut s, History::Doc).unwrap() {
            seen.push(value());
        }
        assert_eq!(seen, [1, 2, 3]);
        assert!(!s.undo().can_redo(History::Doc));
        assert_eq!(s.undo().undo_len(History::Doc), 3);
    }

    #[test]
    fn a_step_undoes_its_changes_newest_first() {
        let mut s = session();
        s.execute("test.two", json!({})).unwrap();
        assert_eq!(s.undo().undo_len(History::Doc), 1);
        undo(&mut s, History::Doc).unwrap();
        redo(&mut s, History::Doc).unwrap();
        let log = LOG.with(|l| l.borrow().clone());
        assert_eq!(log, ["undo b", "undo a", "redo a", "redo b"]);
    }

    #[test]
    fn a_hundred_coalesced_moves_are_one_step() {
        let mut s = session();
        set_to(&mut s, 7);
        for v in 1..=100 {
            drag_to(&mut s, v, "drag-1");
        }
        assert_eq!(value(), 100);
        assert_eq!(s.undo().undo_len(History::Doc), 2);
        assert!(undo(&mut s, History::Doc).unwrap());
        assert_eq!(value(), 7, "one undo takes back the whole drag");
        assert!(redo(&mut s, History::Doc).unwrap());
        assert_eq!(value(), 100, "one redo replays the whole drag");
    }

    #[test]
    fn coalescing_stops_when_the_key_changes() {
        let mut s = session();
        drag_to(&mut s, 1, "a");
        drag_to(&mut s, 2, "a");
        drag_to(&mut s, 3, "b");
        set_to(&mut s, 4); // no key: always its own step
        drag_to(&mut s, 5, "b"); // same key as an older step, but not the top one
        assert_eq!(s.undo().undo_len(History::Doc), 4);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 4);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 3);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 2);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 0, "both `a` moves were one step");
    }

    #[test]
    fn coalescing_stops_after_an_undo_or_redo() {
        let mut s = session();
        drag_to(&mut s, 1, "a");
        drag_to(&mut s, 2, "b");
        undo(&mut s, History::Doc).unwrap();
        redo(&mut s, History::Doc).unwrap();
        drag_to(&mut s, 3, "b");
        assert_eq!(s.undo().undo_len(History::Doc), 3);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 2);
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let mut s = session();
        set_to(&mut s, 1);
        set_to(&mut s, 2);
        undo(&mut s, History::Doc).unwrap();
        assert!(s.undo().can_redo(History::Doc));
        set_to(&mut s, 5);
        assert!(!s.undo().can_redo(History::Doc));
        assert!(!redo(&mut s, History::Doc).unwrap());
        assert_eq!(value(), 5);
        undo(&mut s, History::Doc).unwrap();
        assert_eq!(value(), 1);
    }

    #[test]
    fn the_cap_drops_the_oldest_steps() {
        let mut s = session();
        assert_eq!(s.undo().cap(), DEFAULT_CAP);
        s.undo_mut().set_cap(5);
        for v in 1..=12 {
            set_to(&mut s, v);
        }
        assert_eq!(s.undo().undo_len(History::Doc), 5);
        while undo(&mut s, History::Doc).unwrap() {}
        assert_eq!(value(), 7, "the oldest kept step goes back to 7");
        assert_eq!(s.undo().redo_len(History::Doc), 5);
        while redo(&mut s, History::Doc).unwrap() {}
        assert_eq!(s.undo().undo_len(History::Doc), 5);

        s.undo_mut().set_cap(2);
        assert_eq!(s.undo().undo_len(History::Doc), 2);
        s.undo_mut().set_cap(0);
        assert_eq!(s.undo().cap(), 1);
    }

    #[test]
    fn the_cap_counts_coalesced_drags_once() {
        let mut s = session();
        s.undo_mut().set_cap(3);
        for v in 1..=50 {
            drag_to(&mut s, v, "drag");
        }
        assert_eq!(s.undo().undo_len(History::Doc), 1);
    }

    #[test]
    fn stacks_are_separate() {
        let mut s = session();
        set_to(&mut s, 1);
        s.execute("test.other", json!({"value": 9})).unwrap();
        assert_eq!(s.undo().undo_len(History::Doc), 1);
        assert_eq!(s.undo().undo_len(History::Palette), 1);
        assert!(undo(&mut s, History::Palette).unwrap());
        assert_eq!((value(), OTHER.with(Cell::get)), (1, 0));
        assert!(!undo(&mut s, History::Pick).unwrap());
        assert!(!undo(&mut s, History::None).unwrap());
        s.undo_mut().clear(History::Doc);
        assert!(!s.undo().can_undo(History::Doc));
        assert!(s.undo().can_redo(History::Palette));
    }

    #[test]
    fn untracked_commands_record_nothing() {
        let mut s = session();
        s.execute("test.untracked", json!({"value": 3})).unwrap();
        for t in [History::Doc, History::Pick, History::Palette, History::None] {
            assert!(!s.undo().can_undo(t));
        }
    }

    #[test]
    fn a_failed_command_is_rolled_back_and_not_recorded() {
        let mut s = session();
        set_to(&mut s, 1);
        let err = s
            .execute("test.set", json!({"value": 2, "fail": true}))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert_eq!(value(), 1);
        assert_eq!(s.undo().undo_len(History::Doc), 1);
    }

    #[test]
    fn a_panicking_command_is_rolled_back_and_not_recorded() {
        let mut s = session();
        set_to(&mut s, 1);
        let err = s.execute("test.panic", json!({"value": 2})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert_eq!(value(), 1);
        assert_eq!(s.undo().undo_len(History::Doc), 1);
        set_to(&mut s, 3);
        assert_eq!(s.undo().undo_len(History::Doc), 2);
    }

    #[test]
    fn a_failed_undo_keeps_the_step() {
        let mut s = session();
        drag_to(&mut s, 1, "d");
        drag_to(&mut s, 2, "d");
        drag_to(&mut s, 3, "d");
        FAIL_UNDO.with(|f| f.set(true));
        let err = undo(&mut s, History::Doc).unwrap_err();
        assert_eq!(err.message, "undo failed");
        assert_eq!(value(), 3, "the part already undone is redone");
        assert_eq!(s.undo().undo_len(History::Doc), 1);
        assert!(!s.undo().can_redo(History::Doc));
        FAIL_UNDO.with(|f| f.set(false));
        assert!(undo(&mut s, History::Doc).unwrap());
        assert_eq!(value(), 0);
    }

    #[test]
    fn a_failed_put_back_is_reported() {
        let mut s = session();
        drag_to(&mut s, 1, "d");
        drag_to(&mut s, 2, "d");
        drag_to(&mut s, 3, "d");
        FAIL_UNDO.with(|f| f.set(true));
        FAIL_REDO.with(|f| f.set(true));
        let err = undo(&mut s, History::Doc).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert_eq!(
            err.message,
            "undo failed; putting back the rest also failed: redo failed"
        );
        assert_eq!(s.undo().undo_len(History::Doc), 1);
    }

    #[test]
    fn a_panicking_undo_keeps_the_step() {
        let mut s = session();
        drag_to(&mut s, 1, "d");
        drag_to(&mut s, 2, "d");
        PANIC_UNDO.with(|f| f.set(true));
        let err = undo(&mut s, History::Doc).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert_eq!(err.message, "a change panicked while undoing");
        assert_eq!(value(), 2);
        assert_eq!(s.undo().undo_len(History::Doc), 1);
        PANIC_UNDO.with(|f| f.set(false));
        assert!(undo(&mut s, History::Doc).unwrap());
        assert_eq!(value(), 0);
    }

    #[test]
    fn a_failed_rollback_is_reported_as_internal() {
        let mut s = session();
        set_to(&mut s, 1);
        FAIL_UNDO.with(|f| f.set(true));
        let err = s
            .execute("test.set", json!({"value": 2, "fail": true}))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(
            err.message.contains("failed after changing"),
            "{}",
            err.message
        );
        assert!(err.message.contains("undo failed"), "{}", err.message);
        // The rollback failed, so the change stayed; start the panic case from 1 again.
        VALUE.with(|v| v.set(1));
        PANIC_UNDO.with(|f| f.set(true));
        FAIL_UNDO.with(|f| f.set(false));
        let err = s.execute("test.panic", json!({"value": 3})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(
            err.message.contains("undoing its changes"),
            "{}",
            err.message
        );
    }

    #[test]
    fn redo_respects_a_lowered_cap() {
        let mut s = session();
        for v in 1..=4 {
            set_to(&mut s, v);
        }
        undo(&mut s, History::Doc).unwrap();
        undo(&mut s, History::Doc).unwrap();
        s.undo_mut().set_cap(2);
        redo(&mut s, History::Doc).unwrap();
        assert_eq!(s.undo().undo_len(History::Doc), 2);
    }

    #[test]
    fn undo_as_a_command_is_disabled_when_empty_and_not_recorded() {
        let mut s = session();
        let err = s.execute("test.undo", json!({})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Disabled);
        set_to(&mut s, 4);
        assert_eq!(s.execute("test.undo", json!({})).unwrap(), json!(true));
        assert_eq!(value(), 0);
        assert_eq!(s.undo().redo_len(History::Doc), 1);
    }

    #[test]
    fn joins_says_whether_the_next_step_coalesces() {
        let mut s = session();
        let joins = |s: &Session, k: Option<&str>| s.undo().joins(History::Doc, k);
        assert!(!joins(&s, Some("a")), "an empty stack joins nothing");
        drag_to(&mut s, 1, "a");
        assert!(joins(&s, Some("a")));
        assert!(!joins(&s, Some("b")), "another key starts a new step");
        assert!(!joins(&s, None), "no key never joins");
        assert!(
            !s.undo().joins(History::Palette, Some("a")),
            "stacks are separate"
        );
        assert!(!s.undo().joins(History::None, Some("a")));

        undo(&mut s, History::Doc).unwrap();
        redo(&mut s, History::Doc).unwrap();
        assert!(!joins(&s, Some("a")), "redo closes the step");
        drag_to(&mut s, 2, "a");
        assert!(joins(&s, Some("a")));
        undo(&mut s, History::Doc).unwrap();
        assert!(!joins(&s, Some("a")), "undo closes the step");

        drag_to(&mut s, 3, "a");
        assert!(joins(&s, Some("a")));
        s.undo_mut().clear(History::Doc);
        assert!(!joins(&s, Some("a")), "clear forgets the step");
        drag_to(&mut s, 4, "a");
        assert!(joins(&s, Some("a")));
        set_to(&mut s, 5);
        assert!(!joins(&s, Some("a")), "a keyless step sits on top");
    }

    #[test]
    fn only_a_string_coalesce_param_is_a_key() {
        assert_eq!(coalesce_key(&json!({"coalesce": "k"})), Some("k".into()));
        assert_eq!(coalesce_key(&json!({"coalesce": 3})), None);
        assert_eq!(coalesce_key(&json!({})), None);
    }
}
