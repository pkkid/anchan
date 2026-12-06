# Anchan

Anchan is a Rust desktop app with three tools: **Snap** (screenshot markup), **Pick** (color
picker and palettes) and **Ruler** (borderless pixel ruler). GNOME on Wayland is the primary
platform. Windows and macOS follow.

## Where to look

| Need | Read |
|---|---|
| What a feature should do, the v1 scope, decisions, open questions | `docs/product.md` |
| Milestones and what to build next | `docs/plan.md`, and the board https://github.com/users/pkkid/projects/6 |
| Crates, layers, the command model, surfaces, testing | `docs/architecture.md` |
| Command ids and params (source of truth) | `docs/commands.md` |
| Build, run, test and the local gate | `docs/development.md` |
| Layout, tokens, components, keys, platform look | `docs/ux-guidelines.md` |
| Approved screens | `mockups/anchan.figcraft` (PNGs in `mockups/png/`, built by `mockups/generator/`) |
| Research on reference apps (private, gitignored) | `notes/README.md` |

## Rules

1. **Everything is a command.** Every UI action goes through `Session::execute` with an id from
   `docs/commands.md`. The UI, the CLI and MCP never bypass it. Add the command first, then the
   UI.
2. **The UI is thin.** No logic, rendering or file access in UI crates. Editor behaviour lives
   in `canvas`, pixels in `render`, and files go through `fs` only.
3. **Respect the layers.** A crate only depends on lower layers (`docs/architecture.md` §1).
   Desktop APIs live in `platform-*` crates only.
4. **Never panic, never lose work.** No `unwrap`/`expect`/`panic!` outside tests. Use atomic
   writes, keep every edit undoable, and confirm destructive commands.
5. **Native look.** Follow `docs/ux-guidelines.md` and the mockups. Use tokens, never hard-coded
   colors. The UI is egui; on GNOME, use the Adwaita-style `ui-kit` widgets and the portals.
6. **Tests come with every change**, at the lowest crate that fits, and are never weakened to
   make a gate pass.
7. **Keep docs in step.** When behaviour, a command or a screen changes, update the matching doc
   (and mockup) in the same change.
8. **Reference apps stay in `notes/`.** Copy behaviour, never code, text or assets. Write
   `docs/` in our own words.
9. **Pure Rust.** No C/C++ build dependencies and no GPL/LGPL code (`cargo xtask deps`).
10. **Test locally.** `cargo xtask ci` on this machine is the gate. GitHub Actions only runs a
    minimal Windows and macOS check; never add anything there that can run locally.
11. **Tasks live in GitHub issues** in `pkkid/anchan`, tracked on the project board
    https://github.com/users/pkkid/projects/6 (one GitHub milestone per plan milestone). File new
    work and backlog items there, and move the issue's Status as you work. Each milestone has a
    parent issue ("M0: Decide and scaffold", "M1: Headless core", ...) and its stories are
    sub-issues of that parent.
12. Write without em dashes.
13. **Headless first.** Agents and tests never use the live desktop session: no windows, no
    portal dialogs, no real clipboard, screenshots or session bus. Prove UI with the `ui-kit`
    test harness and snapshots. When the real app must run, use `scripts/headless-run.sh`,
    which gives it a private headless compositor and bus (`docs/development.md`, "Headless
    runs"). `#[ignore]` is no shield, since `cargo xtask ci` runs ignored tests: a test that
    could reach the session points itself at a dead or private bus and display.
