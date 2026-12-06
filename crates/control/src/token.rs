//! The token file: where a running primary listens and the secret a client must send.
//!
//! It lives at `<data dir>/control.json` as `{"port": 41234, "token": "<64 hex>", "pid": 4242}`
//! and is written through [`anchan_fs::write_private`], so on Unix only its owner can read it.
//! A file whose port has no Anchan behind it is stale: it is replaced, never trusted.

use std::path::{Path, PathBuf};

use anchan_core::{Error, ErrorCode, Result};
use anchan_fs::Version;
use serde::{Deserialize, Serialize};

/// The token file's name inside the data dir.
pub const TOKEN_FILE: &str = "control.json";

/// The largest token file read back. Real ones are under 200 bytes.
const MAX_TOKEN_FILE_BYTES: u64 = 4096;

/// Random bytes in a token (shown as twice as many hex digits).
const TOKEN_BYTES: usize = 32;

/// What a token file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenFile {
    /// The loopback port the primary listens on.
    pub port: u16,
    /// The secret every request line must carry.
    pub token: String,
    /// The primary's process id, for people reading the file. Nothing trusts it.
    pub pid: u32,
}

/// The token file's path for a data dir.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(TOKEN_FILE)
}

/// Reads the token file and the version it is at.
///
/// A missing file gives `None` with [`Version::Absent`]. A file that is too large or does not
/// parse gives `None` with its version, so the caller can replace it.
pub fn read(data_dir: &Path) -> Result<(Option<TokenFile>, Version)> {
    let file = path(data_dir);
    match anchan_fs::read_limited(&file, MAX_TOKEN_FILE_BYTES) {
        Ok(contents) => Ok((
            serde_json::from_slice(&contents.bytes).ok(),
            contents.version,
        )),
        Err(e) if e.code == ErrorCode::NotFound => Ok((None, Version::Absent)),
        Err(e) if e.code == ErrorCode::BadParams => Ok((None, anchan_fs::version(&file)?)),
        Err(e) => Err(e),
    }
}

/// Writes the token file over the version the caller read. Fails with `io` ("changed on
/// disk") when another process wrote it first.
pub fn write(data_dir: &Path, token: &TokenFile, expected: &Version) -> Result<Version> {
    let text = serde_json::to_string(token)
        .map_err(|e| Error::internal(format!("cannot encode the token file: {e}")))?;
    anchan_fs::write_private(&path(data_dir), text.as_bytes(), expected)
}

/// A fresh random token from the OS generator, as lowercase hex.
pub fn generate() -> Result<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot get random bytes for the token: {e}"),
        )
    })?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Compares two tokens in time that does not depend on where they first differ.
pub fn matches(expected: &str, given: &str) -> bool {
    let (a, b) = (expected.as_bytes(), given.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_random_hex() {
        let a = generate().unwrap();
        let b = generate().unwrap();
        assert_eq!(a.len(), TOKEN_BYTES * 2);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn matching_needs_the_same_bytes() {
        assert!(matches("abcd", "abcd"));
        assert!(!matches("abcd", "abce"));
        assert!(!matches("abcd", "abc"));
        assert!(!matches("abcd", ""));
    }
}
