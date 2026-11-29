# Command catalogue

This file is the source of truth for command ids (see architecture.md §3). It is a first draft:
the params are sketched, and the final schemas come from the Rust param structs. When you add,
rename or change a command, update this file in the same change.

Effect column: **Q** = Query, **W** = Write, **S** = System, **D** = Destructive (needs
`confirm`). Needs column: **H** = works headless, **Dp** = needs a display, **Wn** = needs the
UI.

## app

| Id | Label | Params | Effect | Needs |
|---|---|---|---|---|
| `app.open` | Open tool | `{ tool: snap \| pick \| pick-mini \| ruler }` | S | Wn |
| `app.quit` | Quit Shade | `{}` | S | H |
| `app.about` | About | `{}` | Q | H |
| `app.commands` | List commands | `{ filter? }` | Q | H |

## settings

| Id | Label | Params | Effect | Needs |
|---|---|---|---|---|
| `settings.get` | Get setting | `{ key? }` | Q | H |
| `settings.set` | Set setting | `{ key, value }` | W | H |
| `settings.reset` | Reset setting | `{ key }` | W | H |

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

| Id | Label | Params | Effect | Needs |
|---|---|---|---|---|
| `snap.capture` | Take screenshot | `{ mode: area \| window \| screen, delay_ms?, pointer? }` | S | Dp |
| `snap.open` | Open image | `{ path }` | W | H |
| `snap.paste` | Paste image | `{}` | S | Dp |
| `snap.new` | Close current image | `{}` | W | H |
| `snap.export` | Save as | `{ path, format?: png \| jpeg \| webp, scale?, quality? }` | W (D if overwriting) | H |
| `snap.save` | Save | `{}` | W | H |
| `snap.copy` | Copy image | `{ as_file?: bool }` | S | Dp |
| `snap.upload` | Upload with command | `{}` | S | H |
| `snap.render` | Render preview | `{ scale?, path? }` | Q | H |
| `snap.inspect` | Describe document | `{}` | Q | H |
| `snap.undo` / `snap.redo` | Undo / Redo | `{}` | W | H |
| `snap.crop.set` | Crop | `{ target: shot \| image, rect?, aspect? }` | W | H |
| `snap.crop.reset` | Reset crop | `{}` | W | H |
| `snap.rotate` | Rotate | `{ quarter_turns }` | W | H |

### snap.annot

| Id | Label | Params | Effect |
|---|---|---|---|
| `snap.annot.add` | Add annotation | `{ kind: pen \| highlighter \| line \| arrow \| rect \| oval \| text \| number \| hide, geometry, style? }` | W |
| `snap.annot.update` | Edit annotation | `{ ids, style?, geometry?, text?, coalesce? }` | W |
| `snap.annot.move` | Move | `{ ids, dx, dy, coalesce? }` | W |
| `snap.annot.delete` | Delete | `{ ids }` | W |
| `snap.annot.reorder` | Reorder | `{ ids, to: front \| back \| forward \| backward \| index }` | W |
| `snap.annot.select` | Select | `{ ids }` (view state, not recorded in history) | Q |
| `snap.annot.clear` | Remove all annotations | `{}` | W |
| `snap.tool.set` | Choose tool | `{ tool }` | W |
| `snap.tool.style.set` | Set tool default style | `{ tool, style }` | W |

### snap.frame

| Id | Label | Params | Effect |
|---|---|---|---|
| `snap.frame.background.set` | Background | `{ kind: none \| solid \| gradient \| image, color?, gradient? { type, angle, stops }, image? }` | W |
| `snap.frame.padding.set` | Padding | `{ percent }` | W |
| `snap.frame.radius.set` | Corner radius | `{ px }` | W |
| `snap.frame.shadow.set` | Shadow | `{ size, offset?, opacity? }` | W |
| `snap.frame.border.set` | Border | `{ width, color }` | W |
| `snap.frame.aspect.set` | Aspect ratio | `{ ratio: auto \| "16:9" \| ... }` | W |
| `snap.frame.balance.set` | Auto balance | `{ on }` | W |
| `snap.look.list` | List looks | `{}` | Q |
| `snap.look.apply` | Apply look | `{ name }` | W |
| `snap.look.save` | Save look | `{ name }` | W |
| `snap.look.delete` | Delete look | `{ name, confirm }` | D |

## pick

| Id | Label | Params | Effect | Needs |
|---|---|---|---|---|
| `pick.sample` | Pick color | `{ multi?: bool }` opens the loupe and returns color(s) | S | Dp |
| `pick.sample_image` | Sample image | `{ path, x, y, size?: 1 \| 3 \| 5 }` | Q | H |
| `pick.set` | Set color | `{ value }` (any parsable format) | W | H |
| `pick.adjust` | Adjust channel | `{ model: rgb \| hsl \| hsv \| cmyk \| oklch, channel, value, coalesce? }` | W | H |
| `pick.alpha.set` | Set opacity | `{ value }` | W | H |
| `pick.revert` | Revert to previous | `{}` | W | H |
| `pick.parse` | Parse color | `{ text }` | Q | H |
| `pick.format` | Format color | `{ format, color? }` | Q | H |
| `pick.format.list` | List formats | `{}` | Q | H |
| `pick.copy` | Copy color | `{ format? }` | S | Dp |
| `pick.paste` | Paste color | `{}` | S | Dp |
| `pick.tints` | Tints and shades | `{ steps? }` | Q | H |
| `pick.harmony` | Harmonies | `{ kind: complement \| analogous \| triadic \| split }` | Q | H |
| `pick.contrast` | Contrast | `{ fg, bg }` (later) | Q | H |
| `pick.undo` / `pick.redo` | Undo / Redo | `{}` | W | H |

## palette

| Id | Label | Params | Effect |
|---|---|---|---|
| `palette.list` | List palettes | `{ query? }` | Q |
| `palette.get` | Get palette | `{ name }` | Q |
| `palette.create` | New palette | `{ name, colors? }` | W |
| `palette.rename` | Rename palette | `{ name, to }` | W |
| `palette.delete` | Delete palette | `{ name, confirm }` | D |
| `palette.activate` | Set active palette | `{ name }` | W |
| `palette.color.add` | Add color | `{ palette?, color, name? }` | W |
| `palette.color.remove` | Remove color | `{ palette?, index }` | W |
| `palette.color.rename` | Rename color | `{ palette?, index, name }` | W |
| `palette.color.move` | Move color | `{ palette?, index, to_index?, to_palette? }` | W |
| `palette.import` | Import | `{ path, format? }` | W |
| `palette.export` | Export | `{ name, path, format: gpl \| ase \| json \| css \| scss \| hex }` | W (D if overwriting) |
| `palette.undo` / `palette.redo` | Undo / Redo | `{}` | W |

## ruler

| Id | Label | Params | Effect | Needs |
|---|---|---|---|---|
| `ruler.show` | Show ruler | `{ orientation?, length? }` | S | Wn |
| `ruler.hide` | Close ruler | `{}` | S | Wn |
| `ruler.rotate` | Rotate | `{}` | W | H |
| `ruler.orientation.set` | Orientation | `{ value: horizontal \| vertical }` | W | H |
| `ruler.length.set` | Length | `{ px }` | W | H |
| `ruler.style.set` | Appearance | `{ background?, foreground?, opacity?, thickness?, font? }` | W | H |
| `ruler.preset.apply` | Apply preset | `{ name: paper \| ink \| highlighter \| glass }` | W | H |
| `ruler.lock.set` | Lock position | `{ on }` | W | H |
| `ruler.keep_on_top` | Keep on top | `{}` (opens the window menu on GNOME) | S | Wn |
| `ruler.readout.set` | Cursor readout | `{ on }` | W | H |
