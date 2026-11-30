# Linux packaging

Files named after the app id `io.github.pkkid.Shade` (see `shade_core::app`):

- `io.github.pkkid.Shade.desktop`: desktop entry with Capture Area, Pick a Color and Show Ruler
  actions that run `shade` CLI lines, each in the running Shade or in a new one. Capture Area
  (`shade snap --area`) takes an area screenshot and opens the Snap editor. Pick a Color
  (`shade pick`) opens the loupe, and a new Shade shows only the loupe. Show Ruler
  (`shade ruler`) shows the ruler in its saved orientation, and a new Shade shows only the
  ruler.
- `io.github.pkkid.Shade.metainfo.xml`: AppStream metainfo stub.
- `icons/hicolor/scalable/apps/io.github.pkkid.Shade.svg`: placeholder icon.

Validate them with:

```sh
desktop-file-validate packaging/linux/io.github.pkkid.Shade.desktop
appstreamcli validate --no-net packaging/linux/io.github.pkkid.Shade.metainfo.xml
```

`cargo test -p shade --test packaging` runs both when they are installed and always checks the
files against the constants.
