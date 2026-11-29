# shade-mcp

MCP server over the command registry, run as `shade mcp`. It lets AI agents drive Shade with
the same commands the UI and the CLI use: every tool call goes through
`Session::execute_envelope` on one session that lives as long as the server.

## Protocol

- **Transport:** stdio. One JSON-RPC 2.0 message per line, UTF-8. stdout carries only
  responses (the server sends no requests or notifications); logs go to stderr. The server
  exits when stdin closes, or after `app.quit` runs.
- **Revisions:** MCP **2026-07-28** (stateless: `server/discover`, and each request's
  `params._meta` holds `io.modelcontextprotocol/protocolVersion` and `.../clientCapabilities`;
  results then carry `resultType: "complete"` and `_meta["io.modelcontextprotocol/serverInfo"]`),
  plus the legacy `initialize` handshake for **2025-11-25** and 2025-06-18. An `initialize`
  with a version we do not speak (including 2025-03-26, which requires JSON-RPC batches) is
  answered with 2025-11-25. A `_meta` version
  we do not speak gets `-32022` with `data: {supported, requested}`.
- **Methods:** `initialize`, `server/discover`, `ping`, `tools/list`, `tools/call`. Others
  get `-32601`. Notifications (no `id`) are never answered and never run anything.
- **Implementation:** hand-written on `serde_json`, no MCP crate (the SDK crates pull in an
  async runtime for what is a small line protocol).

## Tools

- Helpers: `command_list` (`{filter?}`, runs `app.commands`), `command_run`
  (`{id, params?}`) and `command_batch` (`{steps: [{id, params?}], keep_going?}`, stops at the
  first failure unless `keep_going`, and after `app.quit`).
- One tool per registered command, so new commands appear with no change here. The name is
  the id with each `.` as `_` (`palette.add` is `palette_add`), which keeps to
  `[a-zA-Z0-9_-]`, at most 64 long. `ToolTable` maps names back to ids and refuses a registry
  where two ids give one name (`a.b_c` and `a_b.c`) or a name clashes with a helper.
- `inputSchema` is the command's params schema (without `$schema` and `title`). `title` is
  the label. Hints come from `effect`: `Query` is `readOnlyHint` and `idempotentHint`,
  `Destructive` is `destructiveHint`; `openWorldHint` is always false. A `Destructive`
  command's schema lists `confirm` as a required `true`; without it the engine answers
  `needs_confirm`.
- A call result carries the execute envelope as `structuredContent` and as JSON text in
  `content[0]`, with `isError` true when the envelope is not ok. `command_batch` returns
  `{ok, steps: [envelope, ...]}`. Bad tool arguments are a `bad_params` envelope. An unknown
  tool, a missing `name` or non-object `arguments` is a JSON-RPC `-32602`.

## Hostile input

Malformed lines get `-32700` (not JSON or UTF-8) or `-32600` (not a request object, a batch
array, a bad `id`, `jsonrpc` not `"2.0"`) with `id: null` when the id is unknown, and the
server carries on. Lines over 16 MiB are skipped without being held in memory. Message
handling runs under `catch_unwind`, and command panics already become `internal` in the
engine.

## Testing

`shade_mcp::testing` has the scripted client: `Client` over any reader and writer, `spawn`
to run a command such as `shade mcp` as a subprocess (stderr collected on a thread), and
`transcript` to run a `Server` in process over fixed input.

```rust
let mut server = spawn(Command::new(env!("CARGO_BIN_EXE_shade")).arg("mcp"))?;
server.client.initialize()?;
let envelope = server.client.run("app.about", json!({}))?;
let done = server.finish()?; // closes stdin, waits, returns status, stray stdout, stderr
```

Test it alone with `cargo test -p shade-mcp`. `tests/mcp/protocol.rs` covers the handshake,
the stateless revision and a full session over pipes; `tests/mcp/tools.rs` the tool list,
names, hints, confirm and helpers; `tests/mcp/hostile.rs` malformed, huge and random input.
The app's `tests/shade/mcp.rs` runs the real binary.
