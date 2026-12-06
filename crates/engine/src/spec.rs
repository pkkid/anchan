//! What a command is: [`CommandSpec`] and the enums it is described with
//! (docs/architecture.md §3).

use anchan_core::Error;
use schemars::{JsonSchema, Schema};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session::Session;

/// The error a command returns. It is the shared [`anchan_core::Error`], so every surface sees
/// the same codes.
pub type CmdError = Error;

/// Where a key binding applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// Anywhere in the app.
    Global,
    /// The Snap editor.
    Snap,
    /// The Pick window.
    Pick,
    /// The ruler.
    Ruler,
    /// The palettes library, while it has focus.
    Palettes,
    /// The frozen-screen loupe of the eyedropper.
    Loupe,
    /// Snap's area selector over the frozen screen.
    Select,
    /// While a text field has focus.
    TextInput,
}

impl Context {
    /// Every context, for listings and tests.
    pub const ALL: [Context; 8] = [
        Context::Global,
        Context::Snap,
        Context::Pick,
        Context::Ruler,
        Context::Palettes,
        Context::Loupe,
        Context::Select,
        Context::TextInput,
    ];

    /// The snake_case name docs/commands.md and `app.commands` use, such as `"text_input"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Context::Global => "global",
            Context::Snap => "snap",
            Context::Pick => "pick",
            Context::Ruler => "ruler",
            Context::Palettes => "palettes",
            Context::Loupe => "loupe",
            Context::Select => "select",
            Context::TextInput => "text_input",
        }
    }
}

/// What a command does to the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Reads only.
    Query,
    /// Changes the document, settings or palettes, and is undoable or easily reversed.
    Write,
    /// Touches the desktop: capture, clipboard, windows, portals.
    System,
    /// Cannot be undone from the app. Fails with `needs_confirm` unless the params hold
    /// `"confirm": true`.
    Destructive,
}

impl Effect {
    /// The letter docs/commands.md uses in its Effect column.
    pub const fn letter(self) -> &'static str {
        match self {
            Effect::Query => "Q",
            Effect::Write => "W",
            Effect::System => "S",
            Effect::Destructive => "D",
        }
    }
}

/// Which undo stack a command's change goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum History {
    /// The Snap document stack.
    Doc,
    /// The Pick color stack.
    Pick,
    /// The palette stack.
    Palette,
    /// Not recorded.
    None,
}

/// What a session must provide for the command to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// Works in any session, including a headless one.
    Headless,
    /// Needs a desktop session (headless sessions use the Fixture platform).
    Display,
    /// Needs the UI. A session without a window answers `unsupported`.
    Window,
}

impl Needs {
    /// The abbreviation docs/commands.md uses in its Needs column.
    pub const fn abbrev(self) -> &'static str {
        match self {
            Needs::Headless => "H",
            Needs::Display => "Dp",
            Needs::Window => "Wn",
        }
    }
}

/// Why a command is disabled right now. Becomes an error with the `disabled` code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disabled(pub String);

impl Disabled {
    /// A disabled reason.
    pub fn new(reason: impl Into<String>) -> Self {
        Disabled(reason.into())
    }
}

impl From<Disabled> for Error {
    fn from(d: Disabled) -> Self {
        Error::new(anchan_core::ErrorCode::Disabled, d.0)
    }
}

/// A command's params type, erased to two functions: its JSON schema and a check that a JSON
/// value deserializes into it. Build one with [`ParamsSpec::of`].
#[derive(Clone, Copy)]
pub struct ParamsSpec {
    /// The JSON schema of the params struct.
    pub schema: fn() -> Schema,
    /// Checks that a value deserializes into the params struct.
    pub check: fn(&Value) -> Result<(), CmdError>,
}

impl ParamsSpec {
    /// The spec for params struct `P`. `P` must be
    /// `#[derive(Deserialize, JsonSchema)] #[serde(deny_unknown_fields)]`.
    pub const fn of<P: DeserializeOwned + JsonSchema>() -> Self {
        ParamsSpec {
            schema: schema_of::<P>,
            check: check_of::<P>,
        }
    }
}

fn schema_of<P: JsonSchema>() -> Schema {
    schemars::schema_for!(P)
}

fn check_of<P: DeserializeOwned>(value: &Value) -> Result<(), CmdError> {
    parse::<P>(value).map(|_| ())
}

/// Deserializes a command's params. Commands call this at the top of `run`; the session has
/// already checked the same value, so it only fails on a bug.
pub fn parse<P: DeserializeOwned>(value: &Value) -> Result<P, CmdError> {
    P::deserialize(value).map_err(|e| Error::bad_params(e.to_string()))
}

/// An `enabled` check that always passes.
pub fn always(_: &Session, _: &Value) -> Result<(), Disabled> {
    Ok(())
}

/// One command in the registry (docs/architecture.md §3).
#[derive(Clone, Copy)]
pub struct CommandSpec {
    /// Dotted lowercase id, `area.verb` or `area.object.verb`.
    pub id: &'static str,
    /// English label, also the i18n key.
    pub label: &'static str,
    /// Menu path, `""` if the command is not in a menu.
    pub menu: &'static str,
    /// Default key bindings.
    pub keys: &'static [(Context, &'static str)],
    /// The typed params struct.
    pub params: ParamsSpec,
    /// What the command does to the world.
    pub effect: Effect,
    /// Which undo stack records it.
    pub history: History,
    /// What the session must provide.
    pub needs: Needs,
    /// Whether the command can run now, given the session and the (valid) params.
    pub enabled: EnabledFn,
    /// Runs the command and returns plain JSON data.
    pub run: RunFn,
}

/// A command's `run` function.
pub type RunFn = fn(&mut Session, &Value) -> Result<Value, CmdError>;

/// A command's `enabled` check.
pub type EnabledFn = fn(&Session, &Value) -> Result<(), Disabled>;

impl CommandSpec {
    /// A command with params struct `P` and the common defaults: no menu, no keys, no history,
    /// [`Needs::Headless`] and [`always`] enabled. Change a default with the `with_*` methods.
    pub const fn new<P: DeserializeOwned + JsonSchema>(
        id: &'static str,
        label: &'static str,
        effect: Effect,
        run: RunFn,
    ) -> CommandSpec {
        CommandSpec {
            id,
            label,
            menu: "",
            keys: &[],
            params: ParamsSpec::of::<P>(),
            effect,
            history: History::None,
            needs: Needs::Headless,
            enabled: always,
            run,
        }
    }

    /// This command with default key bindings `keys`.
    pub const fn with_keys(self, keys: &'static [(Context, &'static str)]) -> CommandSpec {
        CommandSpec { keys, ..self }
    }

    /// This command recording on the `history` undo stack.
    pub const fn with_history(self, history: History) -> CommandSpec {
        CommandSpec { history, ..self }
    }

    /// This command needing `needs` from the session.
    pub const fn with_needs(self, needs: Needs) -> CommandSpec {
        CommandSpec { needs, ..self }
    }

    /// This command with the `enabled` check.
    pub const fn with_enabled(self, enabled: EnabledFn) -> CommandSpec {
        CommandSpec { enabled, ..self }
    }
}

impl std::fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandSpec")
            .field("id", &self.id)
            .field("effect", &self.effect)
            .field("history", &self.history)
            .field("needs", &self.needs)
            .finish_non_exhaustive()
    }
}

/// Params for commands that take none: `{}`.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::ErrorCode;
    use serde_json::json;

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct P {
        n: u32,
    }

    #[test]
    fn params_spec_checks_and_describes() {
        let spec = ParamsSpec::of::<P>();
        assert!((spec.check)(&json!({"n": 1})).is_ok());
        let err = (spec.check)(&json!({"n": 1, "x": 2})).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
        assert!(err.message.contains("unknown field"), "{}", err.message);
        let schema = serde_json::to_value((spec.schema)()).unwrap();
        assert_eq!(schema["properties"]["n"]["type"], "integer");
    }

    #[test]
    fn disabled_becomes_the_disabled_code() {
        let err: Error = Disabled::new("no image").into();
        assert_eq!(err.code, ErrorCode::Disabled);
        assert_eq!(err.message, "no image");
    }

    #[test]
    fn enums_serialize_snake_case() {
        for c in Context::ALL {
            assert_eq!(json!(c), json!(c.as_str()));
        }
        assert_eq!(json!(Effect::Destructive), json!("destructive"));
        assert_eq!(json!(History::None), json!("none"));
        assert_eq!(json!(Needs::Window), json!("window"));
    }
}
