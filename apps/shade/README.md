# shade

The Shade desktop binary and the CLI in one executable. The CLI is thin: `src/cli.rs` parses
arguments, runs commands on one headless `Session` through `Session::execute_envelope`, and
prints each envelope as one line of JSON. It has no logic of its own.

```sh
shade --version                       # shade 0.1.0 (io.github.pkkid.Shade)
shade commands [--filter <text>]      # the registry with each command's params schema
shade run <id> [--params <json>] [--confirm] [--screen <png>]
shade run <script.jsonl | -> [--keep-going] [--screen <png>]
shade mcp [--screen <png>]            # MCP server on stdin and stdout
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
- `shade mcp` serves every command as an MCP tool over stdio on one session, until stdin
  closes or `app.quit` runs. stdout carries only protocol messages; logs go to stderr. See
  [crates/mcp/README.md](../../crates/mcp/README.md). It exits `0` when stdin closes, `1` if
  stdout fails, `2` for a usage error.
- Every subcommand's session opens the user's config (`shade.json` in the config dir, moved
  by `SHADE_CONFIG_DIR`), so settings and palettes changed through `shade run` or `shade mcp`
  persist. A config that cannot be read is a usage error (`cannot start: ...`).
- Exit codes: `0` when every step succeeds, `1` when a command fails, `2` for usage errors
  (unknown subcommand or option, invalid `--params` JSON, an unreadable script or `--screen`
  file). Usage errors print to stderr and nothing to stdout.

The desktop entry's shortcut lines (`shade snap --area`, `shade pick`, `shade ruler`) are
usage errors until their tools land. A new subcommand is one arm in `cli::parse` and one in
`cli::dispatch`, as `shade mcp` is.

Test it alone with `cargo test -p shade`. The integration tests in `tests/shade/` run the
built binary with `SHADE_DATA_DIR` and `SHADE_CONFIG_DIR` in temp dirs, and compare its
output with an in-process `Session` given the same input (`tests/shade/support.rs`).
`tests/shade/script.rs` holds the script workflows: a workflow is a list of `(id, params)`
steps passed to `check_workflow`. `tests/shade/mcp.rs` drives `shade mcp` as a subprocess with
`shade_mcp::testing::spawn`. `tests/shade/acceptance.rs` is the M1 exit check: over MCP tools
only it creates a palette, adds, adjusts (OKLCH) and renames colors, exports a `.gpl`, compares
it byte for byte with `tests/shade/golden/acceptance.gpl`, re-imports it, and reads the palette
back from `shade.json` in a second server. After an intended change to that output, regenerate
the golden file with `SHADE_BLESS=1 cargo test -p shade --test shade acceptance` and review
the diff; without `SHADE_BLESS` the test only compares. `tests/shade/packaging.rs` checks `packaging/linux/`
against `shade_core::app`.
