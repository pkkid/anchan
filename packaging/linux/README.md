# Linux packaging

Files named after the app id `io.github.pkkid.Shade` (see `shade_core::app`):

- `io.github.pkkid.Shade.desktop`: desktop entry with Capture Area, Pick a Color and Show Ruler
  actions that run `shade` CLI lines. Pick a Color (`shade pick`) works: it opens the loupe in
  the running Shade, or starts one with only the loupe. Capture Area and Show Ruler are usage
  errors until M3 and M4.
- `io.github.pkkid.Shade.metainfo.xml`: AppStream metainfo stub.
- `icons/hicolor/scalable/apps/io.github.pkkid.Shade.svg`: placeholder icon.

Validate them with:

```sh
desktop-file-validate packaging/linux/io.github.pkkid.Shade.desktop
appstreamcli validate --no-net packaging/linux/io.github.pkkid.Shade.metainfo.xml
```

`cargo test -p shade --test packaging` runs both when they are installed and always checks the
files against the constants.
