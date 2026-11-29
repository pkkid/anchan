//! The `palette` area. For now only undo and redo of the palette stack; the rest of the area
//! (docs/commands.md) lands with #17.

use serde_json::Value;

use crate::history;
use crate::session::Session;
use crate::spec::{
    CmdError, CommandSpec, Disabled, Effect, History, Needs, NoParams, ParamsSpec, parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "palette.undo",
        label: "Undo",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_undo,
        run: undo,
    },
    CommandSpec {
        id: "palette.redo",
        label: "Redo",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_redo,
        run: redo,
    },
];

const TARGET: History = History::Palette;

fn can_undo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::undo_enabled(session, TARGET)
}

fn can_redo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::redo_enabled(session, TARGET)
}

/// Undoes the newest palette step. `{ can_undo, can_redo }`.
fn undo(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    history::undo_command(session, TARGET)
}

/// Redoes the newest undone palette step. `{ can_undo, can_redo }`.
fn redo(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    history::redo_command(session, TARGET)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use shade_core::ErrorCode;

    #[test]
    fn undo_and_redo_are_disabled_with_empty_history() {
        let mut s = Session::new().unwrap();
        for id in ["palette.undo", "palette.redo"] {
            let err = s.execute(id, json!({})).unwrap_err();
            assert_eq!(err.code, ErrorCode::Disabled, "{id}");
        }
    }
}
