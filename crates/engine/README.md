# shade-engine

Session, command registry, undo history, keymap, jobs, settings and the palette store.
Every surface (UI, CLI, MCP, control channel) changes state only through
`Session::execute(id, params)`, with an id from [docs/commands.md](../../docs/commands.md).

| Module | What it holds |
|---|---|
| `spec` | `CommandSpec` (docs/architecture.md §3), `Effect`, `History`, `Needs`, `Context`, `Disabled`, `ParamsSpec`, `parse`, `NoParams`. |
| `registry` | `Registry`: specs by id, id validation, nearest-id `suggest`. |
| `session` | `Session` and the execute contract. |
| `envelope` | `Envelope`, the JSON every surface prints for one command. |
| `cmd` | The built-in areas, one file each: `cmd/app.rs`, and later `settings`, `snap`, `pick`, `palette`, `ruler`. |

## The execute contract

`Session::execute` runs these steps in order and stops at the first failure. Errors are the
shared `shade_core::Error`, so the codes are those of docs/architecture.md §3.

1. Look up the id. Unknown ids fail with `unknown_command`, naming the nearest ids.
2. Validate params by deserializing them into the command's params struct, which uses
   `deny_unknown_fields`. `null` means `{}`; any other non-object fails. Failure: `bad_params`.
3. Check the session provides what the command needs. A `Needs::Window` command in a session
   without a window fails with `unsupported`.
4. Run `enabled(&Session, &params)`. Failure: `disabled`, with its reason as the message.
5. For `Effect::Destructive`, require `"confirm": true` in the params, else `needs_confirm`.
6. Run the command. Its own errors pass through unchanged. A panic becomes `internal`.

`execute_envelope` wraps the outcome:

```json
{"ok": true, "result": {"name": "Shade"}}
{"ok": false, "error": {"code": "unknown_command", "message": "...", "suggestions": ["app.about"]}}
```

`suggestions` appears only for `unknown_command`. The CLI and MCP print this envelope as is.

## Adding a command area

1. Create `src/cmd/<area>.rs` exporting `pub(crate) static COMMANDS: &[CommandSpec]`. Copy the
   shape of `cmd/app.rs`.
2. Add `<area>` to the `areas!` list in `src/cmd/mod.rs`. That one line declares the module
   and registers its commands.
3. In docs/commands.md, flip each row you built from `planned` to `available`. The catalogue
   test fails until registry and doc agree on ids, labels, effects and needs.

Each command has:

- a params struct, `#[derive(Deserialize, JsonSchema)] #[serde(deny_unknown_fields)]`, wired
  in with `ParamsSpec::of::<MyParams>()` (use `NoParams` for `{}`). A `Destructive` command's
  struct has `#[serde(default)] confirm: bool`; a contract test checks for it.
- a `run` function `fn(&mut Session, &Value) -> Result<Value, CmdError>` that starts with
  `let p: MyParams = parse(params)?;`. Return plain JSON data, never platform objects.
- an `enabled` function, or `always`.

## Adding session state

State lives in private fields on `Session` (undo history, settings, the palette store, the
platform handle), each with an accessor, and is set up in `Session::with_registry`. Commands
reach it through `&Session` and `&mut Session`, never globals. The engine sees platforms only
through the traits in `shade-platform`, never a `platform-*` crate: `session.platform()` returns
the `Platform` handle, and `Session::with_platform` replaces the default fixture (no screen).

Test it alone with `cargo test -p shade-engine`. Unit tests for each execute step live in
`src/session.rs`; tests over the whole registry (hostile params, closed schemas, confirm, and
the docs/commands.md check) live in `tests/engine.rs`.
