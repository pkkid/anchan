# anchan-control

Loopback JSON-lines control channel used for single-instance hand-off, and for driving a
running Anchan from tests and agents (docs/architecture.md §4). It is the portable
`platform::Instance` transport: tests now, Windows and macOS in M6. On Linux, D-Bus name
ownership stays the single-instance authority.

| Module | What it holds |
|---|---|
| `token` | The token file: read, write (0600 through `anchan_fs::write_private`), generate, compare |
| `server` | `Server`: the primary's listener; requests come out as `platform::Incoming` |
| `client` | `Client`: connect from the token file, `ping`, `request`, raw `send_line` |
| `instance` | `ControlInstance`: `platform::Instance` over the channel |

## Protocol

- **Token file:** `<data dir>/control.json`, `{"port": 41234, "token": "<64 hex>", "pid": 4242}`.
  The token is 32 bytes from the OS generator. On Unix the file is mode 0600 and the token
  is never on disk under a wider mode. `pid` is informational; nothing trusts it.
- **Transport:** TCP on `127.0.0.1` only, at a port the OS picks. One UTF-8 JSON object per
  `\n`-terminated line (a trailing `\r` is ignored). Each request
  line gets exactly one answer line, in order.
- **Request:** `{"token": "...", "id": "<command id>", "params": {...}}`. `params` is
  optional and must be an object; other fields are refused. The answer is the primary's
  execute envelope, unchanged (`{"ok": true, "result": ...}` or
  `{"ok": false, "error": {"code", "message", "suggestions"?}}`).
- **Ping:** a line with only `token` is answered `{"ok": true, "result": {"pid": N}}` by the
  server itself, without reaching the primary's session.
- **Refusals** are error envelope lines, and the server keeps serving:
  - a line over 16 MiB (`MAX_LINE_BYTES`): `bad_params`, the line is read and dropped without
    being held in memory, and the connection carries on;
  - a line that is not a request object, blank lines included: `bad_params`, the connection carries on;
  - a missing or wrong token: `permission_denied`, then the connection is closed;
  - a request the primary does not answer within 30 s, or drops: `io`;
  - more than 16 connections at once: the extra connection gets one answer, a pong for a
    ping (so a busy primary is never taken for a stale one) or `io` for anything else, then
    it is closed. Past 16 such extra connections, new ones are dropped unanswered.
- Idle connections close after 60 s.
- **Shutdown:** dropping the `Server` stops accepting, then waits up to 5 s for every request
  a connection has registered (right after reading its line) to get its answer written, so a
  primary that exits right after a command (the headless one after `pick.loupe.commit` or
  `app.quit`) still delivers that answer.
  Requests still queued that the primary never took are answered `io` at once.

## Single instance

`ControlInstance::acquire` reads the token file. If its port answers a ping with that token,
this process is `Secondary` and `forward` sends each request there and returns the
primary's envelope. Otherwise (no file, unreadable file, nothing listening, or something
that is not Anchan on the port) the file is stale: this process listens, writes a new token
file over the version it read, and becomes `Primary`. The primary gets requests from
`take_requests` or `next_request(timeout)` and answers each with `Incoming::reply`.

Launches at the same instant are settled best effort: a process only becomes primary if its
own file is on disk after its write, and the token file always names a live primary. The
write is compare-then-rename, not a lock, so in a rare interleaving two processes can both
end up primary (one of them then gets no forwarded requests).

Test it alone with `cargo test -p anchan-control`.
