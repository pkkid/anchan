# Command catalogue

This file is the source of truth for command ids (see architecture.md §3). It is a first draft:
the params are sketched, and the final schemas come from the Rust param structs. When you add,
rename or change a command, update this file in the same change.

Status column: **available** means the command is registered in `shade-engine` and runs
today; **planned** means it is designed but not built yet. A test in `crates/engine` keeps this
honest: every registered command must appear here as `available` with a matching label, effect
and needs, and every `available` row must be registered. When you build a command, flip its
row to `available` in the same change.

Effect column: **Q** = Query, **W** = Write, **S** = System, **D** = Destructive (needs
`confirm`). Needs column: **H** = works headless, **Dp** = needs a display, **Wn** = needs the
UI.

## app

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `app.open` | Open tool | `{ tool: snap \| pick \| pick-mini \| ruler }` | S | Wn | planned |
| `app.quit` | Quit Shade | `{}` | S | H | available |
| `app.about` | About | `{}` | Q | H | available |
| `app.commands` | List commands | `{ filter? }` | Q | H | available |

## settings

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `settings.get` | Get setting | `{ key? }` | Q | H | planned |
| `settings.set` | Set setting | `{ key, value }` | W | H | planned |
| `settings.reset` | Reset setting | `{ key }` | W | H | planned |

Keys include:

| Key | Values |
|---|---|
| `general.background` | bool |
| `general.tray` | bool |
| `general.autostart` | bool |
| `general.style` | system \| light \| dark |
| `snap.after_capture.copy` | |
| `snap.after_capture.save` | |
| `snap.after_capture.open_editor` | |
| `snap.close_behaviour` | ask \| copy-close \| close |
| `snap.default_look` | |
| `snap.upload_command` | |
| `pick.after_pick` | copy-show \| copy \| show |
| `pick.starred_formats` | |
| `ruler.*` | |

## snap

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `snap.capture` | Take screenshot | `{ mode: area \| window \| screen, delay_ms?, pointer? }` | S | Dp | planned |
| `snap.open` | Open image | `{ path }` | W | H | planned |
| `snap.paste` | Paste image | `{}` | S | Dp | planned |
| `snap.new` | Close current image | `{}` | W | H | planned |
| `snap.export` | Save as | `{ path, format?: png \| jpeg \| webp, scale?, quality? }` | W (D if overwriting) | H | planned |
| `snap.save` | Save | `{}` | W | H | planned |
| `snap.copy` | Copy image | `{ as_file?: bool }` | S | Dp | planned |
| `snap.upload` | Upload with command | `{}` | S | H | planned |
| `snap.render` | Render preview | `{ scale?, path? }` | Q | H | planned |
| `snap.inspect` | Describe document | `{}` | Q | H | planned |
| `snap.undo` / `snap.redo` | Undo / Redo | `{}` | W | H | planned |
| `snap.crop.set` | Crop | `{ target: shot \| image, rect?, aspect? }` | W | H | planned |
| `snap.crop.reset` | Reset crop | `{}` | W | H | planned |
| `snap.rotate` | Rotate | `{ quarter_turns }` | W | H | planned |

### snap.annot

| Id | Label | Params | Effect | Status |
|---|---|---|---|---|
| `snap.annot.add` | Add annotation | `{ kind: pen \| highlighter \| line \| arrow \| rect \| oval \| text \| number \| hide, geometry, style? }` | W | planned |
| `snap.annot.update` | Edit annotation | `{ ids, style?, geometry?, text?, coalesce? }` | W | planned |
| `snap.annot.move` | Move | `{ ids, dx, dy, coalesce? }` | W | planned |
| `snap.annot.delete` | Delete | `{ ids }` | W | planned |
| `snap.annot.reorder` | Reorder | `{ ids, to: front \| back \| forward \| backward \| index }` | W | planned |
| `snap.annot.select` | Select | `{ ids }` (view state, not recorded in history) | Q | planned |
| `snap.annot.clear` | Remove all annotations | `{}` | W | planned |
| `snap.tool.set` | Choose tool | `{ tool }` | W | planned |
| `snap.tool.style.set` | Set tool default style | `{ tool, style }` | W | planned |

### snap.frame

| Id | Label | Params | Effect | Status |
|---|---|---|---|---|
| `snap.frame.background.set` | Background | `{ kind: none \| solid \| gradient \| image, color?, gradient? { type, angle, stops }, image? }` | W | planned |
| `snap.frame.padding.set` | Padding | `{ percent }` | W | planned |
| `snap.frame.radius.set` | Corner radius | `{ px }` | W | planned |
| `snap.frame.shadow.set` | Shadow | `{ size, offset?, opacity? }` | W | planned |
| `snap.frame.border.set` | Border | `{ width, color }` | W | planned |
| `snap.frame.aspect.set` | Aspect ratio | `{ ratio: auto \| "16:9" \| ... }` | W | planned |
| `snap.frame.balance.set` | Auto balance | `{ on }` | W | planned |
| `snap.look.list` | List looks | `{}` | Q | planned |
| `snap.look.apply` | Apply look | `{ name }` | W | planned |
| `snap.look.save` | Save look | `{ name }` | W | planned |
| `snap.look.delete` | Delete look | `{ name, confirm }` | D | planned |

## pick

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `pick.sample` | Pick color | `{ multi?: bool }` opens the loupe and returns color(s) | S | Dp | planned |
| `pick.sample_image` | Sample image | `{ path, x, y, size?: 1 \| 3 \| 5 }` | Q | H | planned |
| `pick.set` | Set color | `{ value }` (any parsable format) | W | H | planned |
| `pick.adjust` | Adjust channel | `{ model: rgb \| hsl \| hsv \| cmyk \| oklch, channel, value, coalesce? }` | W | H | planned |
| `pick.alpha.set` | Set opacity | `{ value }` | W | H | planned |
| `pick.revert` | Revert to previous | `{}` | W | H | planned |
| `pick.parse` | Parse color | `{ text }` | Q | H | planned |
| `pick.format` | Format color | `{ format, color? }` | Q | H | planned |
| `pick.format.list` | List formats | `{}` | Q | H | planned |
| `pick.copy` | Copy color | `{ format? }` | S | Dp | planned |
| `pick.paste` | Paste color | `{}` | S | Dp | planned |
| `pick.tints` | Tints and shades | `{ steps? }` | Q | H | planned |
| `pick.harmony` | Harmonies | `{ kind: complement \| analogous \| triadic \| split }` | Q | H | planned |
| `pick.contrast` | Contrast | `{ fg, bg }` (later) | Q | H | planned |
| `pick.undo` / `pick.redo` | Undo / Redo | `{}` | W | H | available |

## palette

| Id | Label | Params | Effect | Status |
|---|---|---|---|---|
| `palette.list` | List palettes | `{ query? }` | Q | planned |
| `palette.get` | Get palette | `{ name }` | Q | planned |
| `palette.create` | New palette | `{ name, colors? }` | W | planned |
| `palette.rename` | Rename palette | `{ name, to }` | W | planned |
| `palette.delete` | Delete palette | `{ name, confirm }` | D | planned |
| `palette.activate` | Set active palette | `{ name }` | W | planned |
| `palette.color.add` | Add color | `{ palette?, color, name? }` | W | planned |
| `palette.color.remove` | Remove color | `{ palette?, index }` | W | planned |
| `palette.color.rename` | Rename color | `{ palette?, index, name }` | W | planned |
| `palette.color.move` | Move color | `{ palette?, index, to_index?, to_palette? }` | W | planned |
| `palette.import` | Import | `{ path, format? }` | W | planned |
| `palette.export` | Export | `{ name, path, format: gpl \| ase \| json \| css \| scss \| hex }` | W (D if overwriting) | planned |
| `palette.undo` / `palette.redo` | Undo / Redo | `{}` | W | available |

## ruler

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `ruler.show` | Show ruler | `{ orientation?, length? }` | S | Wn | planned |
| `ruler.hide` | Close ruler | `{}` | S | Wn | planned |
| `ruler.rotate` | Rotate | `{}` | W | H | planned |
| `ruler.orientation.set` | Orientation | `{ value: horizontal \| vertical }` | W | H | planned |
| `ruler.length.set` | Length | `{ px }` | W | H | planned |
| `ruler.style.set` | Appearance | `{ background?, foreground?, opacity?, thickness?, font? }` | W | H | planned |
| `ruler.preset.apply` | Apply preset | `{ name: paper \| ink \| highlighter \| glass }` | W | H | planned |
| `ruler.lock.set` | Lock position | `{ on }` | W | H | planned |
| `ruler.keep_on_top` | Keep on top | `{}` (opens the window menu on GNOME) | S | Wn | planned |
| `ruler.readout.set` | Cursor readout | `{ on }` | W | H | planned |
