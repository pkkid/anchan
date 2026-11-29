//! CSS custom properties and SCSS variables (export only).
//!
//! Each color becomes one variable named from its color name: lower case ASCII letters and
//! digits, with every other run of characters turned into one `-`. A name that leaves nothing
//! becomes `color-<n>` (its 1-based position), a name starting with a digit gets a `color-`
//! prefix, and a repeated name gets `-2`, `-3` and so on. Values are hex, with alpha when not
//! opaque.

use std::collections::HashSet;

use super::{Palette, one_line};
use crate::format::Format;

/// Which syntax to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flavor {
    /// `:root { --name: #RRGGBB; }`
    Css,
    /// `$name: #RRGGBB;`
    Scss,
}

pub(super) fn write(palette: &Palette, flavor: Flavor) -> String {
    let mut out = String::new();
    let title = one_line(&palette.name).replace("*/", "* /");
    if !title.is_empty() {
        match flavor {
            Flavor::Css => out.push_str(&format!("/* {title} */\n")),
            Flavor::Scss => out.push_str(&format!("// {title}\n")),
        }
    }
    if flavor == Flavor::Css {
        out.push_str(":root {\n");
    }
    let mut used = HashSet::new();
    for (i, entry) in palette.colors.iter().enumerate() {
        let name = unique(&mut used, variable_name(&entry.name, i + 1));
        let value = Format::Hex.write(entry.color);
        match flavor {
            Flavor::Css => out.push_str(&format!("  --{name}: {value};\n")),
            Flavor::Scss => out.push_str(&format!("${name}: {value};\n")),
        }
    }
    if flavor == Flavor::Css {
        out.push_str("}\n");
    }
    out
}

/// The variable name for a color name, before de-duplication.
fn variable_name(name: &str, position: usize) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        format!("color-{position}")
    } else if slug.starts_with(|c: char| c.is_ascii_digit()) {
        format!("color-{slug}")
    } else {
        slug.to_owned()
    }
}

/// `name`, or `name-2`, `name-3`... if it is taken. Records the result as taken.
fn unique(used: &mut HashSet<String>, name: String) -> String {
    let mut candidate = name.clone();
    let mut n = 2;
    while used.contains(&candidate) {
        candidate = format!("{name}-{n}");
        n += 1;
    }
    used.insert(candidate.clone());
    candidate
}
