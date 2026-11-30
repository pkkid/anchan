# Attribution

Third-party and contributed assets shipped with Shade, with their source and license. Add a row
whenever an asset is added.

| Asset | Path | Author / source | License |
|---|---|---|---|
| Placeholder app icon | `packaging/linux/icons/hicolor/scalable/apps/io.github.pkkid.Shade.svg` | Original artwork drawn for Shade | CC0-1.0 |
| AppStream metadata | `packaging/linux/io.github.pkkid.Shade.metainfo.xml` | Written for Shade | CC0-1.0 (metadata license) |
| Color name list ("best of" subset, 5000 names, `dist/colornames.bestof.csv` of npm `color-name-list` 14.86.0, unmodified; Shade hides the 191 names in `crates/color/data/color-names-deny.txt`) | `crates/color/data/color-names.csv` (notice in `crates/color/data/color-names.LICENSE`) | David Aerne and contributors, https://github.com/meodai/color-names | MIT |
| Adwaita Sans 51.0 (variable font, Regular file) | `crates/render/assets/fonts/AdwaitaSans-Regular.ttf` (notice in `crates/render/assets/fonts/OFL.txt`) | The Inter Project Authors, Renzhi Li, Jamie Gravendeel, Florian Müllner and the GNOME project, https://gitlab.gnome.org/GNOME/adwaita-fonts | OFL-1.1 |
| Adwaita Mono 51.0 Regular | `crates/render/assets/fonts/AdwaitaMono-Regular.ttf` (notice in `crates/render/assets/fonts/OFL.txt`) | Renzhi Li (Iosevka), Jamie Gravendeel, Florian Müllner and the GNOME project, https://gitlab.gnome.org/GNOME/adwaita-fonts | OFL-1.1 |

## Notices for linked code

- Snap's JPEG export uses the `jpeg-encoder` crate (MIT or Apache-2.0, and IJG). This software
  is based in part on the work of the Independent JPEG Group.
