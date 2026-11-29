# shade

The Shade desktop binary and the CLI in one executable. The CLI is thin: `src/cli.rs` parses
arguments, runs commands on one headless `Session` through `Session::execute_envelope`, and
prints each envelope as one line of JSON. It has no logic of its own.

```sh
shade --version                       # shade 0.1.0 (io.github.pkkid.Shade)
shade commands [--filter <text>]      # the registry with each command's params schema
shade run <id> [--params <json>] [--confirm] [--screen <png>]
shade run <script.jsonl | -> [--keep-going] [--screen <png>]
```

- `shade commands` is `app.commands`: `{"ok": true, "result": {"commands": [...]}}`.
- `shade run <id>` prints the envelope `{"ok": true, "result": ...}` or
  `{"ok": false, "error": {"code", "message", "suggestions"?}}`. `--params` is JSON (absent
  means `{}`); `--confirm` adds `"confirm": true`, which `Destructive` commands require.
- A target ending in `.jsonl`, or `-` for stdin, is a script: one `{"id", "params"?}` object
  per line, blank lines skipped, one envelope line printed per step. It stops at the first
  failing step unless `--keep-going`, and after `app.quit`. A malformed line prints a
  `bad_params` envelope naming the line.
- `--screen <png>` gives the session a Fixture screen (`shade_platform::Fixture`), so capture
  and pick commands work without a desktop.
- Exit codes: `0` when every step succeeds, `1` when a command fails, `2` for usage errors
  (unknown subcommand or option, invalid `--params` JSON, an unreadable script or `--screen`
  file). Usage errors print to stderr and nothing to stdout.

The desktop entry's shortcut lines (`shade snap --area`, `shade pick`, `shade ruler`) are
usage errors until their tools land. A new subcommand (such as `shade mcp`) is one arm in
`cli::parse` and one in `cli::dispatch`.

Test it alone with `cargo test -p shade`. The integration tests in `tests/shade/` run the
built binary with `SHADE_DATA_DIR` and `SHADE_CONFIG_DIR` in temp dirs, and compare its
output with an in-process `Session` given the same input (`tests/shade/support.rs`).
`tests/shade/script.rs` holds the script workflows: a workflow is a list of `(id, params)`
steps passed to `check_workflow`. `tests/shade/packaging.rs` checks `packaging/linux/`
against `shade_core::app`.
