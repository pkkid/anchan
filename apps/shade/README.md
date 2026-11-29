# shade

The Shade desktop binary and the CLI in one executable. For now it only answers
`shade --version` (which prints the name, version and app id from `shade_core::app`) and
`shade --help`. `tests/packaging.rs` checks `packaging/linux/` against those constants.

Test it alone with `cargo test -p shade`.
