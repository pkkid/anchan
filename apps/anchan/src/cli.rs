//! Command line parsing and printing. Everything else goes through `Session::execute`.
//!
//! The CLI is thin (AGENTS.md rule 2): it turns arguments into command ids and params, runs
//! them on one headless [`Session`], and prints each [`Envelope`] as one line of JSON.

use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use anchan_core::{Error, app};
use anchan_engine::{Config, Envelope, Mode, Session, Tool};
use anchan_fs::AppDirs;
use anchan_platform::{Fixture, Platform};
use serde_json::{Map, Value, json};

use crate::launch::{self, Launch};

/// Exit code when every step succeeded.
pub const EXIT_OK: u8 = 0;
/// Exit code when a command failed (or output could not be written).
pub const EXIT_FAILED: u8 = 1;
/// Exit code for a usage error: bad arguments, unreadable input, a bad `--screen`.
pub const EXIT_USAGE: u8 = 2;

/// The help text, also printed after a usage error.
pub const USAGE: &str = "\
Usage: anchan [--version | --help]
       anchan commands [--filter <text>]
       anchan run <id> [--params <json>] [--confirm] [--screen <png>]
       anchan run <script.jsonl | -> [--keep-going] [--screen <png>]
       anchan mcp [--screen <png>]
       anchan pick [--window | --mini] [--screen <png>]
       anchan snap [--area | --window | --screen] [--delay <seconds>] [--pointer]
       anchan snap --open <file>
       anchan ruler [--horizontal | --vertical]
       anchan serve [--screen <png>]

`anchan pick` picks a color (with the magnifier unless pick.magnifier is off; --window opens
the Pick editor, --mini the mini picker) and
`anchan snap` takes a screenshot (--open opens a file; no option opens the Snap window), and
`anchan ruler` shows the ruler (in its saved orientation unless one is given), in the running
Anchan, or starts one. `anchan serve` is a headless primary for tests.
Every command prints one JSON envelope per line: {\"ok\": true, \"result\": ...} or
{\"ok\": false, \"error\": {\"code\", \"message\", \"suggestions\"?}}.
`anchan mcp` serves the commands as MCP tools over stdin and stdout until stdin closes.
Exit codes: 0 when every step succeeds, 1 when a command fails, 2 for usage errors.";

/// What the command line asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// `--version`.
    Version,
    /// `--help`, or no arguments.
    Help,
    /// `commands [--filter <text>]`: runs `app.commands`.
    Commands {
        /// Keep only commands whose id or label contains this.
        filter: Option<String>,
    },
    /// `run ...`.
    Run(RunArgs),
    /// `mcp [--screen <png>]`: the MCP server on stdin and stdout.
    Mcp {
        /// A PNG to use as the fixture screen.
        screen: Option<PathBuf>,
    },
    /// A shortcut line (`pick ...`, `snap ...`, `ruler ...`): forwarded to the running Anchan, or run by a new one.
    Launch {
        /// The command and the window a new primary starts with.
        launch: Launch,
        /// A PNG to use as the fixture screen; runs headless, with no window.
        screen: Option<PathBuf>,
    },
    /// `serve [--screen <png>]`: a headless primary with no window, for tests.
    Serve {
        /// A PNG to use as the fixture screen.
        screen: Option<PathBuf>,
    },
}

/// The arguments of `anchan run`.
#[derive(Debug, Clone, PartialEq)]
pub struct RunArgs {
    /// One command or a script.
    pub target: Target,
    /// A PNG to use as the fixture screen.
    pub screen: Option<PathBuf>,
}

/// What `anchan run` runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// `run <id> [--params <json>] [--confirm]`.
    Command {
        /// The command id.
        id: String,
        /// The parsed `--params` (`null` when absent), with `"confirm": true` merged in.
        params: Value,
    },
    /// `run <script.jsonl | -> [--keep-going]`.
    Script {
        /// The file, or `None` for stdin.
        path: Option<PathBuf>,
        /// Run every line even after one fails.
        keep_going: bool,
    },
}

/// A usage error: what was wrong with the arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage(pub String);

/// Fails with a usage error.
fn usage<T>(message: impl Into<String>) -> Result<T, Usage> {
    Err(Usage(message.into()))
}

/// A session or server that could not start, as a usage error.
pub fn cannot_start(error: Error) -> Usage {
    Usage(format!("cannot start: {}", error.message))
}

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<Action, Usage> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Action::Help);
    };
    let Some(first) = first.to_str() else {
        return usage(format!("argument is not valid UTF-8: {first:?}"));
    };
    let rest: Vec<OsString> = args.collect();
    match first {
        "--version" | "-V" => no_more(rest, Action::Version),
        "--help" | "-h" => no_more(rest, Action::Help),
        "commands" => {
            let filter = only_option("commands", "--filter", rest, text_value)?;
            Ok(Action::Commands { filter })
        }
        "run" => parse_run(rest),
        "mcp" => screen_only("mcp", rest).map(|screen| Action::Mcp { screen }),
        "pick" => parse_pick(rest),
        "snap" => parse_snap(rest),
        "ruler" => parse_ruler(rest),
        "serve" => screen_only("serve", rest).map(|screen| Action::Serve { screen }),
        other if other.starts_with('-') => usage(format!("unknown option '{other}'")),
        other => usage(format!("unknown command '{other}'")),
    }
}

fn no_more(rest: Vec<OsString>, action: Action) -> Result<Action, Usage> {
    match rest.first() {
        None => Ok(action),
        Some(extra) => usage(format!("unexpected argument {extra:?}")),
    }
}

/// One argument after the subcommand: an option with its inline value, or a positional.
enum Arg {
    /// `--name` or `--name=value`.
    Flag(String, Option<String>),
    /// Anything else, kept raw.
    Positional(OsString),
}

/// Splits `--name=value`; keeps positionals as raw `OsString` so paths need not be UTF-8.
fn classify(arg: OsString) -> Result<Arg, Usage> {
    match arg.to_str() {
        Some("-") => Ok(Arg::Positional(arg)),
        Some(text) if text.starts_with('-') => Ok(match text.split_once('=') {
            Some((name, value)) => Arg::Flag(name.to_owned(), Some(value.to_owned())),
            None => Arg::Flag(text.to_owned(), None),
        }),
        Some(_) => Ok(Arg::Positional(arg)),
        None if arg.to_string_lossy().starts_with('-') => {
            usage(format!("argument is not valid UTF-8: {arg:?}"))
        }
        None => Ok(Arg::Positional(arg)),
    }
}

/// The next argument as an option, refusing a positional: for subcommands that take none.
fn option(arg: OsString) -> Result<(String, Option<String>), Usage> {
    match classify(arg)? {
        Arg::Flag(name, inline) => Ok((name, inline)),
        Arg::Positional(p) => usage(format!("unexpected argument {p:?}")),
    }
}

/// The value of an option: inline (`--x=v`) or the next argument (`--x v`).
fn value_of(
    name: &str,
    inline: Option<String>,
    rest: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, Usage> {
    match inline {
        Some(v) => Ok(OsString::from(v)),
        // An option in the value position is a missing value, not the value; a value that
        // starts with `--` is passed inline (`--filter=--x`).
        None => match rest.next() {
            Some(v) if !v.to_string_lossy().starts_with("--") => Ok(v),
            _ => usage(format!("{name} needs a value")),
        },
    }
}

/// An option's value as UTF-8 text.
fn text_value(name: &str, value: OsString) -> Result<String, Usage> {
    value
        .into_string()
        .or_else(|v| usage(format!("{name} is not valid UTF-8: {v:?}")))
}

/// A switch: refuses an inline value, and is then `true`.
fn switch(name: &str, inline: Option<String>) -> Result<bool, Usage> {
    match inline {
        None => Ok(true),
        Some(_) => usage(format!("{name} takes no value")),
    }
}

/// Records one of a set of mutually exclusive switches; repeating the same one is fine.
fn exclusive<T: PartialEq>(slot: &mut Option<T>, picked: T, clash: &str) -> Result<(), Usage> {
    if slot.as_ref().is_some_and(|old| *old != picked) {
        return usage(clash);
    }
    *slot = Some(picked);
    Ok(())
}

/// A subcommand whose only option is `option <value>`; the last one given wins.
fn only_option<T>(
    command: &str,
    option_name: &str,
    rest: Vec<OsString>,
    convert: impl Fn(&str, OsString) -> Result<T, Usage>,
) -> Result<Option<T>, Usage> {
    let mut found = None;
    let mut rest = rest.into_iter();
    while let Some(arg) = rest.next() {
        let (name, inline) = option(arg)?;
        if name != option_name {
            return usage(format!("unknown option '{name}' for {command}"));
        }
        found = Some(convert(&name, value_of(&name, inline, &mut rest)?)?);
    }
    Ok(found)
}

/// A subcommand whose only option is `--screen <png>`.
fn screen_only(command: &str, rest: Vec<OsString>) -> Result<Option<PathBuf>, Usage> {
    only_option(command, "--screen", rest, |_, v| Ok(PathBuf::from(v)))
}

/// `pick` runs the eyedropper (`pick.eyedropper`: the loupe, or the desktop's picker when
/// `pick.magnifier` is off); `--window` opens the Pick editor and `--mini`
/// the mini picker (`app.open` with `mode` full or mini).
fn parse_pick(rest: Vec<OsString>) -> Result<Action, Usage> {
    let mut screen = None;
    let mut window: Option<Mode> = None;
    let mut rest = rest.into_iter();
    while let Some(arg) = rest.next() {
        let (name, inline) = option(arg)?;
        let mode = match name.as_str() {
            "--screen" => {
                screen = Some(PathBuf::from(value_of(&name, inline, &mut rest)?));
                continue;
            }
            "--window" => Mode::Full,
            "--mini" => Mode::Mini,
            _ => return usage(format!("unknown option '{name}' for pick")),
        };
        switch(&name, inline)?;
        exclusive(
            &mut window,
            mode,
            "--window and --mini cannot be used together",
        )?;
    }
    let launch = match window {
        Some(mode) => Launch::open_in(Tool::Pick, mode),
        None => Launch::command("pick.eyedropper", json!({})),
    };
    Ok(Action::Launch { launch, screen })
}

/// The longest `anchan snap --delay`, in seconds: `snap.capture`'s one hour.
const MAX_DELAY_SECONDS: f64 = 3600.0;

/// `snap --area | --window | --screen` is `snap.capture` in that mode, with `--delay`
/// (seconds, may be fractional) as `delay_ms` and `--pointer`. `snap --open FILE` is
/// `snap.open` with the file made absolute, since the running Anchan has its own working dir.
/// `snap` alone opens the Snap window (`app.open`). `--screen` here is the capture mode, so
/// a headless Snap runs on `anchan serve --screen <png>`.
fn parse_snap(rest: Vec<OsString>) -> Result<Action, Usage> {
    let mut mode: Option<&str> = None;
    let mut delay: Option<f64> = None;
    let mut pointer = false;
    let mut open: Option<PathBuf> = None;
    let mut rest = rest.into_iter();
    while let Some(arg) = rest.next() {
        let (name, inline) = option(arg)?;
        let picked = match name.as_str() {
            "--area" => "area",
            "--window" => "window",
            "--screen" => "screen",
            "--delay" => {
                let text = text_value(&name, value_of(&name, inline, &mut rest)?)?;
                delay = Some(delay_seconds(&text)?);
                continue;
            }
            "--pointer" => {
                pointer = switch(&name, inline)?;
                continue;
            }
            "--open" => {
                let path = PathBuf::from(value_of(&name, inline, &mut rest)?);
                if open.is_some() {
                    return usage("--open takes one file");
                }
                open = Some(
                    std::path::absolute(&path)
                        .or_else(|e| usage(format!("--open: {}: {e}", path.display())))?,
                );
                continue;
            }
            _ => return usage(format!("unknown option '{name}' for snap")),
        };
        switch(&name, inline)?;
        let clash = "--area, --window and --screen cannot be used together";
        exclusive(&mut mode, picked, clash)?;
    }
    let launch = match (open, mode) {
        (Some(_), Some(_)) => {
            return usage("--open cannot be used with --area, --window or --screen");
        }
        (Some(_), None) if delay.is_some() || pointer => {
            return usage("--delay and --pointer are for a capture, not --open");
        }
        (Some(path), None) => Launch::in_window(
            Tool::Snap,
            "snap.open",
            json!({ "path": path.to_string_lossy() }),
        ),
        (None, Some(mode)) => {
            let mut params = json!({ "mode": mode });
            if let Some(seconds) = delay {
                // At most 3 600 000, so the cast is exact.
                params["delay_ms"] = json!((seconds * 1000.0).round() as u64);
            }
            if pointer {
                params["pointer"] = json!(true);
            }
            Launch::command("snap.capture", params)
        }
        (None, None) if delay.is_some() || pointer => {
            return usage("--delay and --pointer need --area, --window or --screen");
        }
        (None, None) => Launch::open(Tool::Snap),
    };
    Ok(Action::Launch {
        launch,
        screen: None,
    })
}

/// `ruler` shows the ruler (`ruler.show`) in a new primary's ruler window. `--horizontal` or
/// `--vertical` saves that orientation first; with neither the ruler keeps its saved one.
/// The ruler needs the UI, so there is no `--screen`: a headless primary answers
/// `unsupported`.
fn parse_ruler(rest: Vec<OsString>) -> Result<Action, Usage> {
    let mut orientation: Option<&str> = None;
    for arg in rest {
        let (name, inline) = option(arg)?;
        let picked = match name.as_str() {
            "--horizontal" => "horizontal",
            "--vertical" => "vertical",
            _ => return usage(format!("unknown option '{name}' for ruler")),
        };
        switch(&name, inline)?;
        let clash = "--horizontal and --vertical cannot be used together";
        exclusive(&mut orientation, picked, clash)?;
    }
    let params = match orientation {
        Some(o) => json!({ "orientation": o }),
        None => json!({}),
    };
    Ok(Action::Launch {
        launch: Launch::in_window(Tool::Ruler, "ruler.show", params),
        screen: None,
    })
}

/// `--delay`: seconds from 0 to an hour.
fn delay_seconds(text: &str) -> Result<f64, Usage> {
    match text.trim().parse::<f64>() {
        Ok(s) if (0.0..=MAX_DELAY_SECONDS).contains(&s) => Ok(s),
        Ok(_) => usage(format!(
            "--delay is 0 to {MAX_DELAY_SECONDS} seconds, not {text}"
        )),
        Err(_) => usage(format!("--delay needs a number of seconds, not '{text}'")),
    }
}

/// `run <id> [--params <json>] [--confirm]` or `run <script.jsonl | -> [--keep-going]`, both
/// with `--screen <png>`.
fn parse_run(rest: Vec<OsString>) -> Result<Action, Usage> {
    let mut target: Option<OsString> = None;
    let mut params: Option<String> = None;
    let mut confirm = false;
    let mut keep_going = false;
    let mut screen = None;
    let mut rest = rest.into_iter();
    while let Some(arg) = rest.next() {
        match classify(arg)? {
            Arg::Flag(name, inline) => match name.as_str() {
                "--params" => {
                    params = Some(text_value(&name, value_of(&name, inline, &mut rest)?)?);
                }
                "--screen" => {
                    screen = Some(PathBuf::from(value_of(&name, inline, &mut rest)?));
                }
                "--confirm" => confirm = switch(&name, inline)?,
                "--keep-going" => keep_going = switch(&name, inline)?,
                _ => return usage(format!("unknown option '{name}' for run")),
            },
            Arg::Positional(p) if target.is_none() => target = Some(p),
            Arg::Positional(p) => return usage(format!("unexpected argument {p:?}")),
        }
    }
    let Some(target) = target else {
        return usage("run needs a command id or a script");
    };
    let target = if is_script(&target) {
        if params.is_some() || confirm {
            return usage(
                "--params and --confirm are for one command; a script line has its own params",
            );
        }
        let path = (target != "-").then(|| PathBuf::from(target));
        Target::Script { path, keep_going }
    } else {
        if keep_going {
            return usage("--keep-going is for scripts");
        }
        let id = text_value("the command id", target)?;
        Target::Command {
            id,
            params: command_params(params.as_deref(), confirm)?,
        }
    };
    Ok(Action::Run(RunArgs { target, screen }))
}

/// A script is `-` (stdin) or a path ending in `.jsonl`; anything else is a command id.
fn is_script(target: &OsString) -> bool {
    target == "-" || target.to_string_lossy().ends_with(".jsonl")
}

/// `--params` as JSON (`null` when absent), with `"confirm": true` added for `--confirm`.
/// Params that are not an object are passed on as given, so `execute` reports them.
fn command_params(params: Option<&str>, confirm: bool) -> Result<Value, Usage> {
    let mut value = match params {
        None => Value::Null,
        Some(text) => serde_json::from_str(text)
            .or_else(|e| usage(format!("--params is not valid JSON: {e}")))?,
    };
    if confirm {
        if value.is_null() {
            value = Value::Object(Map::new());
        }
        if let Value::Object(map) = &mut value {
            map.insert("confirm".to_owned(), Value::Bool(true));
        }
    }
    Ok(value)
}

/// Where the CLI reads and writes, so tests can run it in process.
pub struct Io<'a> {
    /// Script input for `run -`.
    pub stdin: &'a mut dyn BufRead,
    /// Envelopes and help.
    pub stdout: &'a mut dyn Write,
    /// Usage errors.
    pub stderr: &'a mut dyn Write,
}

/// Runs the command line and returns the exit code.
pub fn main_with<I: IntoIterator<Item = OsString>>(args: I, io: Io<'_>) -> u8 {
    let result = match parse(args) {
        Ok(action) => dispatch(action, io.stdin, io.stdout, io.stderr),
        Err(usage) => Err(usage),
    };
    match result {
        Ok(code) => code,
        Err(Usage(message)) => {
            // Nothing more to do if stderr itself is closed.
            let _ = writeln!(io.stderr, "anchan: {message}\n{USAGE}");
            EXIT_USAGE
        }
    }
}

/// The version line, from the app identity in `anchan_core::app`.
pub fn version_line() -> String {
    format!("{} {} ({})", app::BIN_NAME, app::VERSION, app::APP_ID)
}

/// Runs a parsed action and returns its exit code.
fn dispatch(
    action: Action,
    stdin: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<u8, Usage> {
    match action {
        Action::Version => Ok(print_line(out, &version_line())),
        Action::Help => Ok(print_line(out, USAGE)),
        Action::Commands { filter } => {
            // Listing the registry needs no config, so it works even when that is unreadable.
            let mut session = Session::new().map_err(cannot_start)?;
            let params = match filter {
                Some(filter) => json!({ "filter": filter }),
                None => Value::Null,
            };
            Ok(run_one(&mut session, "app.commands", params, out))
        }
        Action::Mcp { screen } => {
            let session = new_session(screen)?;
            let mut server = anchan_mcp::Server::new(session).map_err(cannot_start)?;
            // stdout carries only protocol messages; everything else goes to stderr.
            match server.serve(stdin, out, err) {
                Ok(()) => Ok(EXIT_OK),
                Err(e) => {
                    let _ = writeln!(err, "anchan mcp: {e}");
                    Ok(EXIT_FAILED)
                }
            }
        }
        Action::Launch { launch, screen } => launch::launch(&launch, screen.as_deref(), out),
        Action::Serve { screen } => launch::serve(screen.as_deref(), out),
        Action::Run(RunArgs { target, screen }) => {
            let mut session = new_session(screen)?;
            match target {
                Target::Command { id, params } => Ok(run_one(&mut session, &id, params, out)),
                Target::Script { path, keep_going } => match path {
                    None => run_script(&mut session, stdin, keep_going, out),
                    Some(path) => {
                        let contents = anchan_fs::read(&path)
                            .or_else(|e| usage(format!("cannot read script: {}", e.message)))?;
                        let mut reader = io::Cursor::new(contents.bytes);
                        run_script(&mut session, &mut reader, keep_going, out)
                    }
                },
            }
        }
    }
}

/// A headless session on the user's config (`anchan.json` in the config dir, so settings and
/// palettes persist), on a fixture whose screen is `screen` when given.
fn new_session(screen: Option<PathBuf>) -> Result<Session, Usage> {
    let config = AppDirs::from_env()
        .and_then(|dirs| Config::open_in(&dirs))
        .map_err(cannot_start)?;
    let session = Session::new().map_err(cannot_start)?.with_config(config);
    Ok(match screen {
        None => session,
        Some(path) => {
            let fixture = Fixture::from_screen_file(&path)
                .or_else(|e| usage(format!("--screen: {}", e.message)))?;
            session.with_platform(Platform::fixture(&fixture))
        }
    })
}

/// Runs one command and prints its envelope.
fn run_one(session: &mut Session, id: &str, params: Value, out: &mut dyn Write) -> u8 {
    let envelope = session.execute_envelope(id, params);
    print_envelope(out, &envelope)
}

/// One `{"id", "params"?}` object per line; blank lines are skipped. Prints one envelope per
/// step and stops at the first failure unless `keep_going`, or after `app.quit`.
fn run_script(
    session: &mut Session,
    input: &mut dyn BufRead,
    keep_going: bool,
    out: &mut dyn Write,
) -> Result<u8, Usage> {
    let mut code = EXIT_OK;
    let mut raw = Vec::new();
    for index in 0usize.. {
        raw.clear();
        let read = input
            .read_until(b'\n', &mut raw)
            .or_else(|e| usage(format!("cannot read script: {e}")))?;
        if read == 0 {
            break;
        }
        let step = std::str::from_utf8(&raw)
            .map_err(|_| Error::bad_params("not valid UTF-8"))
            .and_then(|line| match line.trim() {
                "" => Ok(None),
                line => script_step(line).map(Some),
            });
        let envelope = match step {
            Ok(None) => continue,
            Ok(Some((id, params))) => session.execute_envelope(&id, params),
            Err(error) => Envelope::err(
                Error::bad_params(format!("script line {}: {}", index + 1, error.message)),
                Vec::new(),
            ),
        };
        let failed = !envelope.is_ok();
        if write_envelope(out, &envelope).is_err() {
            return Ok(EXIT_FAILED);
        }
        if failed {
            code = EXIT_FAILED;
            if !keep_going {
                break;
            }
        }
        if session.quit_requested() {
            break;
        }
    }
    Ok(code)
}

/// Reads one script line: an object with a string `id` and optional `params`.
fn script_step(line: &str) -> Result<(String, Value), Error> {
    let value: Value = serde_json::from_str(line)
        .map_err(|e| Error::bad_params(format!("not valid JSON: {e}")))?;
    let Value::Object(mut map) = value else {
        return Err(Error::bad_params(
            r#"expected {"id": "...", "params": {...}}"#,
        ));
    };
    let id = match map.remove("id") {
        Some(Value::String(id)) => id,
        Some(_) => return Err(Error::bad_params("`id` must be a string")),
        None => return Err(Error::bad_params("missing `id`")),
    };
    let params = map.remove("params").unwrap_or(Value::Null);
    if let Some(key) = map.keys().next() {
        return Err(Error::bad_params(format!(
            "unknown key `{key}`; a line has only `id` and `params`"
        )));
    }
    Ok((id, params))
}

/// Prints the envelope as one line. Returns the exit code for it.
fn print_envelope(out: &mut dyn Write, envelope: &Envelope) -> u8 {
    match write_envelope(out, envelope) {
        Ok(()) if envelope.is_ok() => EXIT_OK,
        // A closed pipe is not worth a panic; report it through the exit code.
        _ => EXIT_FAILED,
    }
}

/// Writes the envelope as one line and flushes.
pub fn write_envelope(out: &mut dyn Write, envelope: &Envelope) -> io::Result<()> {
    writeln!(out, "{}", envelope_text(envelope))?;
    out.flush()
}

/// The envelope as JSON text, or an `internal` failure envelope if it cannot be encoded.
pub fn envelope_text(envelope: &Envelope) -> String {
    serde_json::to_string(envelope).unwrap_or_else(|e| {
        json!({"ok": false, "error": {"code": "internal", "message": e.to_string()}}).to_string()
    })
}

/// Prints one line of text. Returns the exit code for it.
fn print_line(out: &mut dyn Write, text: &str) -> u8 {
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => EXIT_OK,
        Err(_) => EXIT_FAILED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn run(list: &[&str]) -> Action {
        parse(args(list)).unwrap()
    }

    fn err(list: &[&str]) -> String {
        parse(args(list)).unwrap_err().0
    }

    fn command(id: &str, params: Value) -> Action {
        Action::Run(RunArgs {
            target: Target::Command {
                id: id.to_owned(),
                params,
            },
            screen: None,
        })
    }

    #[test]
    fn parses_version_flags() {
        assert_eq!(run(&["--version"]), Action::Version);
        assert_eq!(run(&["-V"]), Action::Version);
        assert!(err(&["--version", "x"]).contains("unexpected"));
    }

    #[test]
    fn no_args_or_help_shows_usage() {
        assert_eq!(run(&[]), Action::Help);
        assert_eq!(run(&["--help"]), Action::Help);
        assert_eq!(run(&["-h"]), Action::Help);
    }

    #[test]
    fn unknown_args_and_subcommands_are_usage_errors() {
        assert_eq!(err(&["--bogus"]), "unknown option '--bogus'");
        assert_eq!(err(&["bogus"]), "unknown command 'bogus'");
    }

    #[test]
    fn parses_mcp() {
        assert_eq!(run(&["mcp"]), Action::Mcp { screen: None });
        assert_eq!(
            run(&["mcp", "--screen", "s.png"]),
            Action::Mcp {
                screen: Some(PathBuf::from("s.png"))
            }
        );
        assert!(err(&["mcp", "--confirm"]).contains("unknown option '--confirm' for mcp"));
        assert!(err(&["mcp", "x"]).contains("unexpected"));
        assert!(err(&["mcp", "--screen"]).contains("needs a value"));
    }

    #[test]
    fn parses_pick() {
        let pick = |list: &[&str]| match run(list) {
            Action::Launch { launch, screen } => (launch, screen),
            other => panic!("{other:?}"),
        };
        let (loupe, screen) = pick(&["pick"]);
        assert_eq!(loupe, Launch::command("pick.eyedropper", json!({})));
        assert_eq!(loupe.opens, None);
        assert_eq!(screen, None);
        let (window, _) = pick(&["pick", "--window"]);
        assert_eq!(window.id, "app.open");
        assert_eq!(window.params, json!({"tool": "pick", "mode": "full"}));
        assert_eq!(window.opens, Some(Tool::Pick));
        let (mini, screen) = pick(&["pick", "--mini", "--screen=s.png"]);
        assert_eq!(mini.params, json!({"tool": "pick", "mode": "mini"}));
        assert_eq!(mini.opens, Some(Tool::Pick));
        assert_eq!(screen, Some(PathBuf::from("s.png")));
        assert_eq!(pick(&["pick", "--mini", "--mini"]).0.params["mode"], "mini");
        assert!(err(&["pick", "--window", "--mini"]).contains("cannot be used together"));
        assert!(err(&["pick", "--mini=yes"]).contains("takes no value"));
        assert!(err(&["pick", "--area"]).contains("unknown option '--area' for pick"));
        assert!(err(&["pick", "x"]).contains("unexpected"));
        assert!(err(&["pick", "--screen"]).contains("needs a value"));
    }

    fn snap(list: &[&str]) -> Launch {
        match run(list) {
            Action::Launch {
                launch,
                screen: None,
            } => launch,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_snap_captures() {
        let area = snap(&["snap", "--area"]);
        assert_eq!(
            area,
            Launch::command("snap.capture", json!({"mode": "area"}))
        );
        assert_eq!(
            area.opens, None,
            "the editor opens after the capture, not before"
        );
        assert_eq!(
            snap(&["snap", "--window", "--pointer"]).params,
            json!({"mode": "window", "pointer": true})
        );
        assert_eq!(
            snap(&["snap", "--delay", "5", "--screen"]).params,
            json!({"mode": "screen", "delay_ms": 5000})
        );
        assert_eq!(
            snap(&["snap", "--area", "--delay=0.25", "--area"]).params,
            json!({"mode": "area", "delay_ms": 250})
        );
        assert_eq!(
            snap(&["snap", "--area", "--delay", "3600"]).params["delay_ms"],
            3_600_000
        );
        assert_eq!(snap(&["snap"]), Launch::open(Tool::Snap));
    }

    #[test]
    fn parses_snap_open() {
        let open = snap(&["snap", "--open", "shot.png"]);
        assert_eq!(open.id, "snap.open");
        assert_eq!(open.opens, Some(Tool::Snap));
        let path = PathBuf::from(open.params["path"].as_str().unwrap());
        assert!(path.is_absolute(), "{path:?}");
        assert!(path.ends_with("shot.png"));
        let absolute = std::env::temp_dir().join("M3.21 a b.anchan");
        let given = absolute.to_str().unwrap();
        assert_eq!(
            snap(&["snap", &format!("--open={given}")]).params,
            json!({"path": given})
        );
    }

    #[test]
    fn bad_snap_flag_combinations_are_usage_errors() {
        for (list, message) in [
            (
                &["snap", "--area", "--window"][..],
                "cannot be used together",
            ),
            (&["snap", "--screen", "--area"], "cannot be used together"),
            (
                &["snap", "--open", "a.png", "--area"],
                "--open cannot be used",
            ),
            (
                &["snap", "--window", "--open", "a.png"],
                "--open cannot be used",
            ),
            (
                &["snap", "--open", "a.png", "--delay", "3"],
                "are for a capture",
            ),
            (
                &["snap", "--open", "a.png", "--pointer"],
                "are for a capture",
            ),
            (&["snap", "--open", "a", "--open", "b"], "one file"),
            (&["snap", "--delay", "3"], "need --area"),
            (&["snap", "--pointer"], "need --area"),
            (&["snap", "--area", "--delay"], "needs a value"),
            (&["snap", "--area", "--delay", "soon"], "number of seconds"),
            (&["snap", "--area", "--delay", "-1"], "0 to 3600"),
            (&["snap", "--area", "--delay", "3601"], "0 to 3600"),
            (&["snap", "--area", "--delay", "NaN"], "0 to 3600"),
            (&["snap", "--open"], "needs a value"),
            (&["snap", "--area=yes"], "takes no value"),
            (&["snap", "--pointer=no", "--area"], "takes no value"),
            (&["snap", "--mini"], "unknown option '--mini' for snap"),
            (&["snap", "--area", "x.png"], "unexpected"),
        ] {
            assert!(err(list).contains(message), "{list:?}: {}", err(list));
        }
        // The usage line names both forms.
        assert!(USAGE.contains("anchan snap [--area | --window | --screen]"));
        assert!(USAGE.contains("anchan snap --open <file>"));
    }

    #[test]
    fn parses_ruler() {
        let ruler = |list: &[&str]| match run(list) {
            Action::Launch {
                launch,
                screen: None,
            } => launch,
            other => panic!("{other:?}"),
        };
        let shown = ruler(&["ruler"]);
        assert_eq!(
            shown,
            Launch::in_window(Tool::Ruler, "ruler.show", json!({}))
        );
        assert_eq!(shown.opens, Some(Tool::Ruler));
        assert_eq!(
            ruler(&["ruler", "--vertical"]).params,
            json!({"orientation": "vertical"})
        );
        assert_eq!(
            ruler(&["ruler", "--horizontal", "--horizontal"]).params,
            json!({"orientation": "horizontal"})
        );
        for (list, message) in [
            (
                &["ruler", "--vertical", "--horizontal"][..],
                "cannot be used together",
            ),
            (&["ruler", "--vertical=yes"], "takes no value"),
            (
                &["ruler", "--screen", "s.png"],
                "unknown option '--screen' for ruler",
            ),
            (&["ruler", "--mini"], "unknown option '--mini' for ruler"),
            (&["ruler", "vertical"], "unexpected"),
        ] {
            assert!(err(list).contains(message), "{list:?}: {}", err(list));
        }
        assert!(USAGE.contains("anchan ruler [--horizontal | --vertical]"));
    }

    #[test]
    fn parses_serve() {
        assert_eq!(run(&["serve"]), Action::Serve { screen: None });
        assert_eq!(
            run(&["serve", "--screen", "s.png"]),
            Action::Serve {
                screen: Some(PathBuf::from("s.png"))
            }
        );
        assert!(err(&["serve", "--window"]).contains("unknown option '--window' for serve"));
    }

    #[test]
    fn parses_commands() {
        assert_eq!(run(&["commands"]), Action::Commands { filter: None });
        let about = Action::Commands {
            filter: Some("about".to_owned()),
        };
        assert_eq!(run(&["commands", "--filter", "about"]), about);
        assert_eq!(run(&["commands", "--filter=about"]), about);
        assert!(err(&["commands", "--filter"]).contains("needs a value"));
        assert!(err(&["commands", "--filter", "--bogus"]).contains("needs a value"));
        assert_eq!(
            run(&["commands", "--filter=--x"]),
            Action::Commands {
                filter: Some("--x".to_owned())
            }
        );
        assert!(err(&["run", "a.b", "--params", "--confirm"]).contains("needs a value"));
        assert!(err(&["commands", "--confirm"]).contains("unknown option"));
        assert!(err(&["commands", "x"]).contains("unexpected"));
    }

    #[test]
    fn parses_one_command() {
        assert_eq!(
            run(&["run", "app.about"]),
            command("app.about", Value::Null)
        );
        assert_eq!(
            run(&["run", "--params", r#"{"a":1}"#, "app.about"]),
            command("app.about", json!({"a": 1}))
        );
        assert_eq!(
            run(&["run", "app.about", "--confirm"]),
            command("app.about", json!({"confirm": true}))
        );
        assert_eq!(
            run(&["run", "app.about", "--params={\"a\":1}", "--confirm"]),
            command("app.about", json!({"a": 1, "confirm": true}))
        );
        // Non-objects reach `execute`, which rejects them as bad_params.
        assert_eq!(
            run(&["run", "app.about", "--params", "[1]", "--confirm"]),
            command("app.about", json!([1]))
        );
        assert!(err(&["run", "app.about", "--params", "{"]).contains("not valid JSON"));
        assert!(err(&["run"]).contains("needs a command id"));
        assert!(err(&["run", "a.b", "c.d"]).contains("unexpected"));
        assert!(err(&["run", "a.b", "--keep-going"]).contains("for scripts"));
        assert!(err(&["run", "a.b", "--confirm=yes"]).contains("takes no value"));
        assert!(err(&["run", "a.b", "--nope"]).contains("unknown option"));
    }

    #[test]
    fn parses_scripts() {
        assert_eq!(
            run(&["run", "steps.jsonl", "--keep-going", "--screen", "s.png"]),
            Action::Run(RunArgs {
                target: Target::Script {
                    path: Some(PathBuf::from("steps.jsonl")),
                    keep_going: true,
                },
                screen: Some(PathBuf::from("s.png")),
            })
        );
        assert_eq!(
            run(&["run", "-"]),
            Action::Run(RunArgs {
                target: Target::Script {
                    path: None,
                    keep_going: false
                },
                screen: None,
            })
        );
        assert!(err(&["run", "s.jsonl", "--confirm"]).contains("own params"));
        assert!(err(&["run", "s.jsonl", "--params", "{}"]).contains("own params"));
    }

    #[test]
    fn script_lines_are_strict() {
        assert_eq!(
            script_step(r#"{"id": "app.about"}"#).unwrap(),
            ("app.about".to_owned(), Value::Null)
        );
        assert_eq!(
            script_step(r#"{"id": "a.b", "params": {"x": 1}}"#).unwrap(),
            ("a.b".to_owned(), json!({"x": 1}))
        );
        for bad in [
            "{",
            "[]",
            r#"{"params": {}}"#,
            r#"{"id": 1}"#,
            r#"{"id": "a.b", "x": 1}"#,
        ] {
            assert!(script_step(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn closed_stdout_is_a_failure_not_a_panic() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut stdin = io::empty();
        let mut stderr = Vec::new();
        let io = Io {
            stdin: &mut stdin,
            stdout: &mut Closed,
            stderr: &mut stderr,
        };
        assert_eq!(main_with(args(&["run", "app.about"]), io), EXIT_FAILED);
    }
}
