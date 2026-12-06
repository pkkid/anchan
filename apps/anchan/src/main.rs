//! The Anchan desktop binary and CLI in one executable.
#![forbid(unsafe_code)]

use std::process::ExitCode;

mod cli;
mod crash;
mod launch;

fn main() -> ExitCode {
    crash::install();
    let stdin = std::io::stdin();
    let mut stdin = stdin.lock();
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    let io = cli::Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    ExitCode::from(cli::main_with(std::env::args_os().skip(1), io))
}
