# Development

How to build, run and test Shade, and how work moves through the project board.

## Prerequisites

- Rust stable, at the version pinned in `rust-toolchain.toml` (currently 1.100.0). With rustup
  the pin is picked up automatically. Without rustup (for example Fedora's packaged `rust` and
  `cargo`), install a toolchain of at least that version, plus `rustfmt` and `clippy`.
- Linux: GNOME on Wayland is the primary target. No C or C++ toolchain or system UI libraries
  are needed, because Shade is pure Rust.
- `gh`, the GitHub CLI, for issues and pull requests.

## Workspace

The layout and layers are described in [architecture.md](architecture.md) §1. Each folder
under `crates/` is a library whose package is named `shade-<folder>` (so `crates/core` is
`shade-core`, which avoids a clash with Rust's own `core`). `apps/shade` is the one binary.

Shared settings live at the workspace root:

- `Cargo.toml`: edition 2024, resolver 3, shared package metadata, `[workspace.dependencies]`
  and `[workspace.lints]`. Every crate sets `[lints] workspace = true`.
- `[workspace.lints]` denies `unwrap_used`, `expect_used`, `panic`, `todo` and
  `unimplemented`. `clippy.toml` allows unwrap, expect and panic inside tests only.
- Every crate starts with `#![forbid(unsafe_code)]`. The `platform-*` crates may relax this to
  `deny` when they need OS bindings.
- `rustfmt.toml`: formatting rules for `cargo fmt`.

## Build and run

```sh
cargo build --workspace
cargo run -p shade -- --version
```

## Test

```sh
cargo test --workspace          # everything
cargo test -p shade-color       # one crate on its own
```

Each crate's README names its own test command. Tests go in the lowest crate that fits.

### The local gate

`cargo xtask ci` is the gate and runs on this machine before every push: fmt, clippy, every
test, and the layer, deps and test-layout checks (see architecture.md §10). Until the `xtask`
crate lands (issue #2), run its core steps by hand:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
cargo test --workspace
```

### GitHub Actions

`.github/workflows/portability.yml` is the only workflow. It catches Windows and macOS breaks
and nothing else; anything that can run locally stays local, so never add fmt, clippy, xtask
checks or heavy tests there.

- Runs on `windows-latest` and `macos-latest`, for pull requests into any branch and pushes to
  `main`. A newer push cancels the older run on the same PR or branch.
- Skips changes that only touch `docs/`, `mockups/`, `notes/`, Markdown files or licenses.
- Steps: toolchain from `rust-toolchain.toml`, cache, `cargo build --workspace`, then
  `cargo test` for the headless core crates only.
- The headless core crates are every crate except `shade-ui`, `shade-ui-kit`, the `shade`
  app and the `platform-*` backends for other OSes. They are listed in `CORE_CRATES` at the
  top of the workflow, and each matrix entry adds its own backend (`shade-platform-windows` or
  `shade-platform-macos`). When you add a headless crate, add it to `CORE_CRATES`.

## Tasks and the project board

Work is tracked as GitHub issues in `pkkid/shade` on the project board
<https://github.com/users/pkkid/projects/6>, with one GitHub milestone per plan milestone in
[plan.md](plan.md). Each milestone has a parent issue (for example "M0: Decide and scaffold")
and its stories are sub-issues of it.

An issue moves across the board's Status column as work happens:

1. **Todo**: filed, with a goal, a scope and a "Done when" list.
2. **In Progress**: someone has picked it up and created a branch for it.
3. **Done**: its pull request is merged and every "Done when" line is met. Close the issue.

File new work and backlog items as issues there rather than in docs or code comments.

