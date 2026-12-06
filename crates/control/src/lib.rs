//! Loopback JSON-lines control channel used for single-instance hand-off.
//!
//! A primary Anchan runs a [`Server`] on `127.0.0.1` at a random port and writes the port and a
//! random token to the [token file](token) in its data dir. A [`Client`] reads that file,
//! connects, and sends one request per line; each line gets one envelope line back, in order
//! (docs/architecture.md §4). [`ControlInstance`] builds `platform::Instance` on top: the
//! first process becomes primary, later ones forward their command to it.
//!
//! The wire format is in this crate's README.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod client;
pub mod instance;
pub mod server;
pub mod token;

pub use client::Client;
pub use instance::ControlInstance;
pub use server::Server;
pub use token::TokenFile;

use std::io::{self, BufRead, Write};
use std::time::Duration;

use anchan_core::Error;
use anchan_engine::Envelope;
use serde::Deserialize;
use serde_json::Value;

/// The longest request or answer line: 16 MiB, newline not counted. A longer request gets a
/// `bad_params` error line and is skipped.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// How long the server waits for the primary to answer a request, and so roughly how long a
/// client waits for its envelope.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// One request line as it arrives. No `id` makes it a ping.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestLine {
    token: Option<String>,
    id: Option<String>,
    params: Option<Value>,
}

/// What reading one line found.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    /// A whole line, without its newline.
    Text(Vec<u8>),
    /// A line over the limit; its bytes were read and dropped up to the newline.
    TooLong,
    /// The stream ended before any byte of a new line.
    Eof,
}

/// Reads one `\n`-terminated line of at most `limit` bytes without ever holding more than
/// that in memory. A last line without a newline still counts as a line.
fn read_line(reader: &mut impl BufRead, limit: usize) -> io::Result<Line> {
    let mut buf = Vec::new();
    let mut too_long = false;
    let mut seen_any = false;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(chunk) => chunk,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            return Ok(match (seen_any, too_long) {
                (false, _) => Line::Eof,
                (true, true) => Line::TooLong,
                (true, false) => Line::Text(buf),
            });
        }
        seen_any = true;
        let (take, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        if !too_long {
            if buf.len().saturating_add(take) > limit {
                too_long = true;
                buf = Vec::new();
            } else {
                buf.extend_from_slice(chunk.get(..take).unwrap_or_default());
            }
        }
        reader.consume(if done { take.saturating_add(1) } else { take });
        if done {
            return Ok(if too_long {
                Line::TooLong
            } else {
                Line::Text(buf)
            });
        }
    }
}

/// Writes `line` and its newline in one write, then flushes.
fn write_line(writer: &mut impl Write, line: &[u8]) -> io::Result<()> {
    let mut bytes = Vec::with_capacity(line.len().saturating_add(1));
    bytes.extend_from_slice(line);
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()
}

/// An error as the envelope line text every surface prints.
fn error_line(error: Error) -> String {
    envelope_line(Envelope::err(error, Vec::new()))
}

/// An envelope as one line of JSON text.
fn envelope_line(envelope: Envelope) -> String {
    serde_json::to_string(&envelope).unwrap_or_else(|_| {
        r#"{"ok":false,"error":{"code":"internal","message":"cannot encode the envelope"}}"#
            .to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(input: &[u8], limit: usize) -> Vec<Line> {
        // A tiny buffer so lines cross chunk boundaries.
        let mut reader = io::BufReader::with_capacity(3, input);
        let mut out = Vec::new();
        loop {
            let line = read_line(&mut reader, limit).unwrap();
            if line == Line::Eof {
                return out;
            }
            out.push(line);
        }
    }

    #[test]
    fn lines_split_on_newlines_across_chunks() {
        assert_eq!(
            lines(b"abcdef\n\nxy", 8),
            [
                Line::Text(b"abcdef".to_vec()),
                Line::Text(Vec::new()),
                Line::Text(b"xy".to_vec())
            ]
        );
    }

    #[test]
    fn a_long_line_is_dropped_and_the_next_one_still_reads() {
        assert_eq!(
            lines(b"123456789\nok\n12345678\n", 8),
            [
                Line::TooLong,
                Line::Text(b"ok".to_vec()),
                Line::Text(b"12345678".to_vec())
            ]
        );
        assert_eq!(lines(b"123456789", 8), [Line::TooLong]);
    }

    #[test]
    fn error_lines_are_failure_envelopes() {
        let text = error_line(Error::bad_params("nope"));
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "bad_params");
        assert_eq!(v["error"]["message"], "nope");
    }
}
