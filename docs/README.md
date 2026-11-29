# Shade docs

Shade is one Rust application with three tools:

- **Snap**: screenshot capture and markup.
- **Pick**: color picker, color editor and palettes.
- **Ruler**: a borderless on-screen pixel ruler.

GNOME on Linux is the primary platform. Windows and macOS follow shortly after the first release.

| Doc | What it covers |
|---|---|
| [product.md](product.md) | What Shade does: each tool's features, the v1 scope, launch modes, platforms, packaging, decisions so far and open questions |
| [architecture.md](architecture.md) | How Shade is built: workspace layout, layers, the command model, surfaces (UI, CLI, MCP), platform backends, rendering, storage, testing |
| [commands.md](commands.md) | The command catalogue. It is the source of truth for command ids |
| [ux-guidelines.md](ux-guidelines.md) | How Shade looks and behaves: the shared shell, design tokens, components, interaction rules, per-tool layouts, platform notes |

## Mockups

The approved and in-progress screens live in [`mockups/shade.figcraft`](../mockups/shade.figcraft),
which is a FigCraft file with Overview, Snap, Pick and Ruler pages. PNG exports are in
`mockups/png/`. Open questions are pinned as comments on the canvas.

## Rules for these docs

- `docs/` describes how Shade should be built and behave, in our own words. Research on other
  apps lives in the private, gitignored `notes/` folder.
- When behaviour or a command changes, update the matching doc in the same change.
- Plain Markdown, no em dashes.
