//! The keymap: which command a key press runs, in which context.
//!
//! Bindings come from two places: each [`CommandSpec`]'s `keys` (a key that runs the command
//! with `{}`), and [`EXTRA`], a small table for bindings that carry params or that live in a
//! context the command's own spec does not name (Ctrl+Z for `palette.undo` in the palettes
//! library). [`Keymap::resolve`] looks in the given context first, then in
//! [`Context::Global`], so a context binding shadows a global one on purpose. Two bindings for
//! the same accelerator in one context are a bug, and building the keymap fails.
//!
//! Accelerators are written `Ctrl+Shift+Z`: modifiers (`Ctrl`, `Alt`, `Shift`, `Super`) in any
//! order and case, joined by `+`, then one key (`Z`, `1`, `Escape`, `F1`, `+`). Matching
//! ignores modifier order and case.

use std::collections::HashMap;

use serde_json::Value;
use shade_core::Error;

use crate::registry::Registry;
use crate::spec::{CommandSpec, Context};

/// A binding outside a spec's `keys`: a key, the command it runs and that command's params.
#[derive(Debug, Clone, Copy)]
pub struct ExtraBinding {
    /// Where the binding applies.
    pub context: Context,
    /// The accelerator, as in a spec's `keys`.
    pub accel: &'static str,
    /// The command id.
    pub id: &'static str,
    /// The params, as JSON object text. They must pass the command's params check.
    pub params: &'static str,
}

/// The built-in extra bindings. Add a row here for a key that needs params (such as Ctrl+1
/// for `pick.copy { starred: 1 }`) or that belongs to a
/// context other than the one its command's spec names. docs/commands.md (Keys) lists every
/// binding, and a test keeps the two in step.
pub static EXTRA: &[ExtraBinding] = &[
    // The palettes library takes Ctrl+Z from the Pick color while it has focus.
    ExtraBinding {
        context: Context::Palettes,
        accel: "Ctrl+Z",
        id: "palette.undo",
        params: "{}",
    },
    ExtraBinding {
        context: Context::Palettes,
        accel: "Ctrl+Shift+Z",
        id: "palette.redo",
        params: "{}",
    },
    // Ctrl+1..3 copy the current color in the starred formats.
    ExtraBinding {
        context: Context::Pick,
        accel: "Ctrl+1",
        id: "pick.copy",
        params: r#"{"starred": 1}"#,
    },
    ExtraBinding {
        context: Context::Pick,
        accel: "Ctrl+2",
        id: "pick.copy",
        params: r#"{"starred": 2}"#,
    },
    ExtraBinding {
        context: Context::Pick,
        accel: "Ctrl+3",
        id: "pick.copy",
        params: r#"{"starred": 3}"#,
    },
];

/// What one key press runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    /// Where the binding applies.
    pub context: Context,
    /// The accelerator as written in the spec or [`EXTRA`], for menus and tooltips.
    pub accel: &'static str,
    /// The command id, for [`Session::execute`](crate::Session::execute).
    pub id: &'static str,
    /// The params to run it with (an object, `{}` for a spec's own keys).
    pub params: Value,
}

/// Every key binding of a registry, by context and accelerator.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    bindings: Vec<Binding>,
    index: HashMap<(Context, String), usize>,
}

impl Keymap {
    /// The keymap of the built-in commands plus [`EXTRA`].
    pub fn builtin() -> Result<Keymap, Error> {
        Keymap::new(&Registry::builtin()?, EXTRA)
    }

    /// The keymap of `registry`'s spec keys plus `extra`. Fails with `internal`, naming the
    /// binding, when an accelerator does not parse, an extra binding names an unknown command
    /// or params its command rejects, or two bindings share an accelerator in one context.
    pub fn new(registry: &Registry, extra: &[ExtraBinding]) -> Result<Keymap, Error> {
        let mut map = Keymap::default();
        for spec in registry.iter() {
            for &(context, accel) in spec.keys {
                map.add(Binding {
                    context,
                    accel,
                    id: spec.id,
                    params: Value::Object(serde_json::Map::new()),
                })?;
            }
        }
        for x in extra {
            let spec: &CommandSpec = registry.get(x.id).ok_or_else(|| {
                Error::internal(format!(
                    "key {} in {} runs `{}`, which is not registered",
                    x.accel,
                    x.context.as_str(),
                    x.id
                ))
            })?;
            let params: Value = serde_json::from_str(x.params).map_err(|e| {
                Error::internal(format!("params of key {} for `{}`: {e}", x.accel, x.id))
            })?;
            if !params.is_object() {
                return Err(Error::internal(format!(
                    "params of key {} for `{}` must be a JSON object",
                    x.accel, x.id
                )));
            }
            (spec.params.check)(&params).map_err(|e| {
                Error::internal(format!(
                    "params of key {} for `{}`: {}",
                    x.accel, x.id, e.message
                ))
            })?;
            map.add(Binding {
                context: x.context,
                accel: x.accel,
                id: spec.id,
                params,
            })?;
        }
        Ok(map)
    }

    fn add(&mut self, binding: Binding) -> Result<(), Error> {
        let key = normalize(binding.accel)
            .map_err(|e| Error::internal(format!("key of `{}`: {}", binding.id, e.message)))?;
        let slot = (binding.context, key);
        if let Some(&i) = self.index.get(&slot) {
            let other = &self.bindings[i];
            return Err(Error::internal(format!(
                "{} in {} is bound twice: `{}` and `{}`",
                binding.accel,
                binding.context.as_str(),
                other.id,
                binding.id
            )));
        }
        self.index.insert(slot, self.bindings.len());
        self.bindings.push(binding);
        Ok(())
    }

    /// The binding a press of `accel` runs in `context`: the context's own, else the global
    /// one. An accelerator that does not parse binds nothing.
    pub fn resolve(&self, context: Context, accel: &str) -> Option<&Binding> {
        let key = normalize(accel).ok()?;
        let find = |c: Context| {
            self.index
                .get(&(c, key.clone()))
                .and_then(|&i| self.bindings.get(i))
        };
        find(context).or_else(|| find(Context::Global))
    }

    /// Every binding, spec keys in registration order first, then the extras.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// The bindings that run command `id`, for menus and tooltips.
    pub fn keys_for<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Binding> + 'a {
        self.bindings.iter().filter(move |b| b.id == id)
    }
}

/// Modifiers in their canonical order.
const MODIFIERS: [&str; 4] = ["ctrl", "alt", "shift", "super"];

/// The canonical form of an accelerator, used to match: lowercase modifiers in a fixed order,
/// then the lowercase key, joined by `+` (`"ctrl+shift+z"`). Fails with `bad_params` on an
/// empty key, an unknown or repeated modifier, or a key with spaces.
pub fn normalize(accel: &str) -> Result<String, Error> {
    let bad = |why: &str| Error::bad_params(format!("accelerator `{accel}`: {why}"));
    let (mods, key) = match accel.strip_suffix("++") {
        // `Ctrl++` is Ctrl and the plus key; a lone `+` is the plus key.
        Some(rest) => (rest, "+"),
        None if accel == "+" => ("", "+"),
        None => match accel.rsplit_once('+') {
            Some((mods, key)) => (mods, key),
            None => ("", accel),
        },
    };
    if key.is_empty() {
        return Err(bad("no key"));
    }
    if key.chars().any(char::is_whitespace) {
        return Err(bad("a key has no spaces"));
    }
    let mut seen = [false; MODIFIERS.len()];
    if !mods.is_empty() {
        for m in mods.split('+') {
            let m = m.to_ascii_lowercase();
            let m = match m.as_str() {
                "control" => "ctrl",
                "meta" | "logo" => "super",
                other => other,
            };
            let Some(i) = MODIFIERS.iter().position(|&k| k == m) else {
                return Err(bad("unknown modifier"));
            };
            if seen[i] {
                return Err(bad("repeated modifier"));
            }
            seen[i] = true;
        }
    }
    let mut out: Vec<String> = MODIFIERS
        .iter()
        .zip(seen)
        .filter(|(_, on)| *on)
        .map(|(m, _)| (*m).to_owned())
        .collect();
    out.push(key.to_lowercase());
    Ok(out.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Effect, History, Needs, NoParams, ParamsSpec, always};
    use serde_json::json;
    use shade_core::ErrorCode;

    #[test]
    fn normalize_ignores_modifier_order_and_case() {
        assert_eq!(normalize("Ctrl+Shift+Z").unwrap(), "ctrl+shift+z");
        assert_eq!(normalize("shift+CONTROL+z").unwrap(), "ctrl+shift+z");
        assert_eq!(normalize("Super+Alt+F1").unwrap(), "alt+super+f1");
        assert_eq!(normalize("Escape").unwrap(), "escape");
        assert_eq!(normalize("Ctrl++").unwrap(), "ctrl++");
        assert_eq!(normalize("+").unwrap(), "+");
        for bad in ["", "Ctrl+", "Hyper+Z", "Ctrl+Ctrl+Z", "Ctrl+Page Up"] {
            let err = normalize(bad).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{bad}");
        }
    }

    fn run(_: &mut crate::Session, _: &Value) -> Result<Value, crate::CmdError> {
        Ok(json!({}))
    }

    const fn spec(id: &'static str, keys: &'static [(Context, &'static str)]) -> CommandSpec {
        CommandSpec {
            id,
            label: "x",
            menu: "",
            keys,
            params: ParamsSpec::of::<NoParams>(),
            effect: Effect::Query,
            history: History::None,
            needs: Needs::Headless,
            enabled: always,
            run,
        }
    }

    static A: CommandSpec = spec("test.a", &[(Context::Global, "Ctrl+Z")]);
    static B: CommandSpec = spec("test.b", &[(Context::Pick, "Ctrl+Z")]);
    static CLASH: CommandSpec = spec("test.clash", &[(Context::Pick, "control+z")]);
    static BROKEN: CommandSpec = spec("test.broken", &[(Context::Pick, "Hyper+Z")]);

    fn registry(specs: &[&'static CommandSpec]) -> Registry {
        Registry::from_specs(specs.iter().copied()).unwrap()
    }

    #[test]
    fn a_context_binding_shadows_the_global_one() {
        let map = Keymap::new(&registry(&[&A, &B]), &[]).unwrap();
        assert_eq!(map.resolve(Context::Pick, "ctrl+z").unwrap().id, "test.b");
        assert_eq!(map.resolve(Context::Snap, "Ctrl+Z").unwrap().id, "test.a");
        assert!(map.resolve(Context::Pick, "Ctrl+Y").is_none());
        assert!(map.resolve(Context::Pick, "Hyper+Y").is_none());
        assert_eq!(map.keys_for("test.b").count(), 1);
    }

    #[test]
    fn two_bindings_for_one_accel_in_one_context_fail() {
        let err = Keymap::new(&registry(&[&B, &CLASH]), &[]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(err.message.contains("bound twice"), "{}", err.message);
        let extra = [ExtraBinding {
            context: Context::Global,
            accel: "Ctrl+Z",
            id: "test.b",
            params: "{}",
        }];
        let err = Keymap::new(&registry(&[&A, &B]), &extra).unwrap_err();
        assert!(err.message.contains("bound twice"), "{}", err.message);
    }

    #[test]
    fn broken_bindings_fail_to_build() {
        let err = Keymap::new(&registry(&[&BROKEN]), &[]).unwrap_err();
        assert!(err.message.contains("test.broken"), "{}", err.message);
        let x = |id, params| ExtraBinding {
            context: Context::Snap,
            accel: "Ctrl+1",
            id,
            params,
        };
        for (extra, why) in [
            (x("test.nope", "{}"), "not registered"),
            (x("test.a", "{"), "params"),
            (x("test.a", "[]"), "JSON object"),
            (x("test.a", r#"{"x":1}"#), "unknown field"),
        ] {
            let err = Keymap::new(&registry(&[&A]), &[extra]).unwrap_err();
            assert_eq!(err.code, ErrorCode::Internal);
            assert!(err.message.contains(why), "{why}: {}", err.message);
        }
    }

    #[test]
    fn extra_bindings_carry_their_params() {
        let extra = [ExtraBinding {
            context: Context::Snap,
            accel: "Ctrl+1",
            id: "test.a",
            params: "{}",
        }];
        let map = Keymap::new(&registry(&[&A]), &extra).unwrap();
        let b = map.resolve(Context::Snap, "Ctrl+1").unwrap();
        assert_eq!((b.id, &b.params, b.accel), ("test.a", &json!({}), "Ctrl+1"));
        assert!(map.resolve(Context::Pick, "Ctrl+1").is_none());
    }
}
