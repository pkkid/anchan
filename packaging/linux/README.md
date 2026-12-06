# Linux packaging

Files named after the app id `io.github.pkkid.Anchan` (see `anchan_core::app`):

- `io.github.pkkid.Anchan.desktop`: desktop entry with Capture Area, Pick a Color and Show Ruler
  actions that run `anchan` CLI lines, each in the running Anchan or in a new one. Capture Area
  (`anchan snap --area`) takes an area screenshot and opens the Snap editor. Pick a Color
  (`anchan pick`) opens the loupe, and a new Anchan shows only the loupe. Show Ruler
  (`anchan ruler`) shows the ruler in its saved orientation, and a new Anchan shows only the
  ruler.
- `io.github.pkkid.Anchan.metainfo.xml`: AppStream metainfo stub.
- `icons/hicolor/scalable/apps/io.github.pkkid.Anchan.svg`: the app icon, a butterfly pea flower.

Validate them with:

```sh
desktop-file-validate packaging/linux/io.github.pkkid.Anchan.desktop
appstreamcli validate --no-net packaging/linux/io.github.pkkid.Anchan.metainfo.xml
```

`cargo test -p anchan --test packaging` runs both when they are installed and always checks the
files against the constants.
