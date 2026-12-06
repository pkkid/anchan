# Attribution

Third-party and contributed assets shipped with Anchan, with their source and license. Add a row
whenever an asset is added.

| Asset | Path | Author / source | License |
|---|---|---|---|
| App icon | `packaging/linux/icons/hicolor/scalable/apps/io.github.pkkid.Anchan.svg` | Original artwork drawn for Anchan (butterfly pea flower on a Gruvbox tile) | CC0-1.0 |
| AppStream metadata | `packaging/linux/io.github.pkkid.Anchan.metainfo.xml` | Written for Anchan | CC0-1.0 (metadata license) |
| Color name list ("best of" subset, 5000 names, `dist/colornames.bestof.csv` of npm `color-name-list` 14.86.0, unmodified; Anchan hides the 191 names in `crates/color/data/color-names-deny.txt`) | `crates/color/data/color-names.csv` (notice in `crates/color/data/color-names.LICENSE`) | David Aerne and contributors, https://github.com/meodai/color-names | MIT |
| Adwaita Sans 51.0 (variable font, Regular file) | `crates/render/assets/fonts/AdwaitaSans-Regular.ttf` (notice in `crates/render/assets/fonts/OFL.txt`) | The Inter Project Authors, Renzhi Li, Jamie Gravendeel, Florian Müllner and the GNOME project, https://gitlab.gnome.org/GNOME/adwaita-fonts | OFL-1.1 |
| Adwaita Mono 51.0 Regular | `crates/render/assets/fonts/AdwaitaMono-Regular.ttf` (notice in `crates/render/assets/fonts/OFL.txt`) | Renzhi Li (Iosevka), Jamie Gravendeel, Florian Müllner and the GNOME project, https://gitlab.gnome.org/GNOME/adwaita-fonts | OFL-1.1 |
| Material Symbols Rounded (subset of the variable font at google/material-design-icons commit `10ecc147`, instanced at wght 400, FILL 0, GRAD 0, opsz 20; glyphs listed in `crates/ui-kit/assets/icons/icons.txt`, made by `scripts/icon-subset.py`) | `crates/ui-kit/assets/icons/MaterialSymbolsRounded-Subset.ttf` (license in `crates/ui-kit/assets/icons/LICENSE`) | Google LLC, https://github.com/google/material-design-icons | Apache-2.0 |

## Notices for linked code

- Snap's JPEG export uses the `jpeg-encoder` crate (MIT or Apache-2.0, and IJG). This software
  is based in part on the work of the Independent JPEG Group.
