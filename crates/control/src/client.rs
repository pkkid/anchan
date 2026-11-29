//! The sending side: connect to a running primary and send request lines.

use std::io::{BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use shade_core::{Error, ErrorCode, Result};

use crate::{ANSWER_TIMEOUT, Line, MAX_LINE_BYTES, TokenFile, read_line, token};

/// How long connecting, and a ping, may take before the primary counts as gone.
const PING_TIMEOUT: Duration = Duration::from_secs(2);

/// One connection to a running Shade.
#[derive(Debug)]
pub struct Client {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    token: String,
}

impl Client {
    /// Connects to the Shade whose token file is in `data_dir`. Fails with `not_found` when
    /// there is no readable token file, and `io` when nothing answers on its port.
    pub fn connect(data_dir: &Path) -> Result<Client> {
        match token::read(data_dir)? {
            (Some(file), _) => Client::connect_to(&file),
            (None, _) => Err(Error::not_found(format!(
                "no running Shade: no valid {} in {}",
                token::TOKEN_FILE,
                data_dir.display()
            ))),
        }
    }

    /// Connects to the port a token file names.
    pub fn connect_to(file: &TokenFile) -> Result<Client> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, file.port));
        let stream = TcpStream::connect_timeout(&addr, PING_TIMEOUT).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot reach the running Shade on port {}: {e}", file.port),
            )
        })?;
        let _ = stream.set_nodelay(true);
        let read_half = stream.try_clone().map_err(io)?;
        Ok(Client {
            reader: BufReader::new(read_half),
            writer: stream,
            token: file.token.clone(),
        })
    }

    /// Checks the other end is a Shade that knows our token. Returns its process id.
    pub fn ping(&mut self) -> Result<u32> {
        let line = json!({ "token": self.token }).to_string();
        let answer = self.exchange(line.as_bytes(), PING_TIMEOUT)?;
        let value: Value = serde_json::from_str(&answer)
            .map_err(|e| Error::new(ErrorCode::Io, format!("bad ping answer: {e}")))?;
        if value.get("ok") != Some(&Value::Bool(true)) {
            return Err(Error::new(ErrorCode::Io, format!("ping refused: {answer}")));
        }
        value
            .pointer("/result/pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| Error::new(ErrorCode::Io, "ping answer has no pid"))
    }

    /// Runs one command in the running Shade and returns its envelope line as JSON text.
    pub fn request(&mut self, id: &str, params: &Value) -> Result<String> {
        let line = json!({ "token": self.token, "id": id, "params": params }).to_string();
        self.send_line(line.as_bytes())
    }

    /// Sends one raw line (a newline is added) and returns the answer line. For tests and
    /// tools that need to send something [`Client::request`] would not.
    pub fn send_line(&mut self, line: &[u8]) -> Result<String> {
        // The server waits ANSWER_TIMEOUT for the primary, then answers with an error line.
        self.exchange(line, ANSWER_TIMEOUT.saturating_add(Duration::from_secs(5)))
    }

    fn exchange(&mut self, line: &[u8], timeout: Duration) -> Result<String> {
        self.writer.set_read_timeout(Some(timeout)).map_err(io)?;
        let mut bytes = Vec::with_capacity(line.len().saturating_add(1));
        bytes.extend_from_slice(line);
        bytes.push(b'\n');
        self.writer.write_all(&bytes).map_err(io)?;
        self.writer.flush().map_err(io)?;
        match read_line(&mut self.reader, MAX_LINE_BYTES).map_err(io)? {
            Line::Text(answer) => String::from_utf8(answer)
                .map_err(|_| Error::new(ErrorCode::Io, "the answer line is not UTF-8")),
            Line::TooLong => Err(Error::new(ErrorCode::Io, "the answer line is too long")),
            Line::Eof => Err(Error::new(
                ErrorCode::Io,
                "the running Shade closed the connection without answering",
            )),
        }
    }
}

fn io(e: std::io::Error) -> Error {
    Error::new(ErrorCode::Io, format!("control channel: {e}"))
}
