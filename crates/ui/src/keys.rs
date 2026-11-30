//! Keys: egui key events, plus the focused [`Context`], go through the engine [`Keymap`].
//!
//! [`handle`] runs at the start of a window's frame, before any widget sees input. Each key
//! press is written as an accelerator (`Ctrl+Shift+Z`) and resolved in the window's context,
//! or in `text_input` while a text field has focus. A bound press runs its command through
//! [`Cx::run`] and is taken out of the input, so a widget does not act on it too. Unbound
//! presses are left alone.

use egui::{Event, Key, Modifiers};
use shade_engine::{Context, Keymap};

use crate::dispatch::Cx;

/// The accelerator text of a key with modifiers, as the keymap writes it: `Ctrl+Shift+Z`,
/// `Escape`, `Ctrl++`. The macOS Command key counts as Ctrl.
pub fn accel(key: Key, modifiers: Modifiers) -> String {
    let mut out = String::new();
    if modifiers.ctrl || modifiers.mac_cmd {
        out.push_str("Ctrl+");
    }
    if modifiers.alt {
        out.push_str("Alt+");
    }
    if modifiers.shift {
        out.push_str("Shift+");
    }
    out.push_str(key_name(key));
    out
}

/// The keymap's name for a key: the symbol for punctuation, egui's name otherwise.
fn key_name(key: Key) -> &'static str {
    match key {
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Questionmark => "?",
        other => other.name(),
    }
}

/// The context keys resolve in: `text_input` while a text field has focus, else `window`. A
/// focused button or slider keeps the window's context.
pub fn focus_context(ctx: &egui::Context, window: Context) -> Context {
    if ctx.text_edit_focused() {
        Context::TextInput
    } else {
        window
    }
}

/// The accelerator of one input event, when it is a key press. egui turns Ctrl+C, Ctrl+X and
/// Ctrl+V into clipboard events (an image on the clipboard pastes as `PasteImage`), so those
/// map back to their keys. Inside a text field they resolve to nothing and reach the field.
fn event_accel(event: &Event) -> Option<String> {
    match event {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => Some(accel(*key, *modifiers)),
        Event::Copy => Some("Ctrl+C".into()),
        Event::Cut => Some("Ctrl+X".into()),
        Event::Paste(_) | Event::PasteImage(_) => Some("Ctrl+V".into()),
        _ => None,
    }
}

/// Runs the commands bound to this frame's key presses in `window`'s context (see the module
/// docs) and returns their ids, in order.
pub fn handle(
    ctx: &egui::Context,
    keymap: &Keymap,
    window: Context,
    cx: &mut Cx,
) -> Vec<&'static str> {
    let context = focus_context(ctx, window);
    let mut bound = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let Some(binding) = event_accel(event).and_then(|a| keymap.resolve(context, &a)) else {
                return true;
            };
            bound.push((binding.id, binding.params.clone()));
            false
        });
    });
    for (id, params) in &bound {
        let _ = cx.run(id, params.clone());
    }
    bound.into_iter().map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_match_the_keymap_spelling() {
        assert_eq!(accel(Key::Z, Modifiers::CTRL), "Ctrl+Z");
        assert_eq!(
            accel(Key::Z, Modifiers::CTRL | Modifiers::SHIFT),
            "Ctrl+Shift+Z"
        );
        assert_eq!(accel(Key::Escape, Modifiers::NONE), "Escape");
        assert_eq!(accel(Key::Num1, Modifiers::CTRL), "Ctrl+1");
        assert_eq!(accel(Key::Plus, Modifiers::CTRL), "Ctrl++");
        assert_eq!(accel(Key::Q, Modifiers::MAC_CMD), "Ctrl+Q");
    }

    #[test]
    fn every_builtin_binding_is_reachable_from_some_key() {
        let keymap = Keymap::builtin().unwrap();
        let keys: Vec<Key> = Key::ALL.to_vec();
        let mods = [
            Modifiers::NONE,
            Modifiers::CTRL,
            Modifiers::CTRL | Modifiers::SHIFT,
            Modifiers::SHIFT,
            Modifiers::ALT,
        ];
        for b in keymap.bindings() {
            let found = keys.iter().any(|&k| {
                mods.iter().any(|&m| {
                    keymap
                        .resolve(b.context, &accel(k, m))
                        .is_some_and(|r| r.id == b.id && r.accel == b.accel)
                })
            });
            assert!(found, "no egui key reaches {} in {:?}", b.accel, b.context);
        }
    }
}
