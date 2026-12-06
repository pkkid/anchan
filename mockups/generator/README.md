# Mockup generator

These Python scripts build `../anchan.figcraft`. They write a FigCraft command script
(`anchan.jsonl`), and FigCraft's headless CLI runs it. Edit the scripts and rebuild, rather than
hand-editing the `.figcraft` file. If someone edits the file in FigCraft, carry those changes back
into the scripts before the next rebuild.

| File | What |
|---|---|
| `kit.py` | The DSL: frames, text, icons (16 px paths), buttons, segmented controls, sliders, swatches, popovers and menus, plus the design tokens |
| `shell.py` | The shared Snap/Pick shell: header, tool rail, stage, inspector, palette tray, OSD pill |
| `snap.py`, `pick.py`, `ruler.py`, `overview.py` | One function per screen |
| `build.py` | Lays the screens out on the four pages and adds the canvas comments |
| `checker.png` | The checkerboard tile used behind alpha |

## Rebuild

The FigCraft AppImage carries `figcraft-cli`. Extract it once:

```sh
mkdir -p /tmp/figx && cd /tmp/figx && ~/Sources/appimages/figcraft.appimage --appimage-extract
FC=/tmp/figx/squashfs-root/usr/bin/figcraft-cli
```

Then, from this folder:

```sh
python3 -I build.py
$FC run anchan.jsonl --out ../anchan.figcraft \
  --automation-read-root "$PWD" --automation-write-root "$PWD/.."
for p in Overview Snap Pick Ruler; do
  rm -rf "../png/$p"; mkdir -p "../png/$p"
  $FC export ../anchan.figcraft --page "$p" --out "../png/$p" --automation-write-root "$PWD/.."
done
```

The script is all-or-nothing: if any step fails, nothing is written, and the error names the
step. `$FC commands` lists every FigCraft command and its params. In a script, a later step
refers to the layer an earlier step created with `{"$step": N}`.
