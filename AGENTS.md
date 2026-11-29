# Shade

Shade is a Rust desktop app with three tools: **Snap** (screenshot markup), **Pick** (color
picker and palettes) and **Ruler** (borderless pixel ruler). GNOME on Wayland is the primary
platform. Windows and macOS follow.

## Where to look

| Need | Read |
|---|---|
| What a feature should do, the v1 scope, decisions, open questions | `docs/product.md` |
| Milestones and what to build next | `docs/plan.md` |
| Crates, layers, the command model, surfaces, testing | `docs/architecture.md` |
| Command ids and params (source of truth) | `docs/commands.md` |
| Layout, tokens, components, keys, platform look | `docs/ux-guidelines.md` |
| Approved screens | `mockups/shade.figcraft` (PNGs in `mockups/png/`, built by `mockups/generator/`) |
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
   colors. On GNOME, use Adwaita widgets and the portals.
6. **Tests come with every change**, at the lowest crate that fits, and are never weakened to
   make a gate pass.
7. **Keep docs in step.** When behaviour, a command or a screen changes, update the matching doc
   (and mockup) in the same change.
8. **Reference apps stay in `notes/`.** Copy behaviour, never code, text or assets. Write
   `docs/` in our own words.
9. Write without em dashes.
