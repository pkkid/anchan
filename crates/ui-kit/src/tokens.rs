//! Design tokens (docs/ux-guidelines.md §4) and their mapping onto egui's `Style`.
//!
//! [`Tokens`] holds every named color, radius, spacing step, type size and shadow. Widgets read
//! them and never write a color of their own. [`Tokens::adwaita`] builds the libadwaita set for
//! a [`Scheme`] and an accent; the accent comes from the system (the Settings portal on GNOME),
//! so it is an input and the accent text color is derived from it the way libadwaita does.
//! [`apply`] maps the tokens onto egui's `Style` and `Visuals`.

use anchan_color::{Oklab, Oklch, map_oklch};
use anchan_core::Color;
use egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle,
    Theme, Vec2,
};

use crate::fonts;

/// Dark or light style. On GNOME it follows the system's preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    Dark,
    Light,
}

impl Scheme {
    /// The matching egui theme.
    pub fn theme(self) -> Theme {
        match self {
            Scheme::Dark => Theme::Dark,
            Scheme::Light => Theme::Light,
        }
    }

    /// Lower-case name, used in snapshot names (`tokens-dark`).
    pub fn name(self) -> &'static str {
        match self {
            Scheme::Dark => "dark",
            Scheme::Light => "light",
        }
    }
}

/// The named colors of docs/ux-guidelines.md §4, plus the shadow color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// Window background.
    pub window_bg: Color32,
    /// The stage.
    pub view_bg: Color32,
    /// Header bar, tray and floating rails.
    pub headerbar_bg: Color32,
    /// The inspector.
    pub sidebar_bg: Color32,
    /// Cards and list rows.
    pub card_bg: Color32,
    /// Expanded or emphasised cards.
    pub card_bg_raised: Color32,
    /// Popovers, menus and dialogs.
    pub popover_bg: Color32,
    /// The track of a segmented control, over the surface it sits on.
    pub segment_track_bg: Color32,
    /// The active segment, raised on the track: at least 1.4:1 against it.
    pub segment_active_bg: Color32,
    /// Separators and outlines.
    pub border: Color32,
    /// Primary text.
    pub fg: Color32,
    /// Secondary text and labels.
    pub fg_dim: Color32,
    /// Primary buttons, the active tool, switches. The system accent.
    pub accent_bg: Color32,
    /// Links, accent text and focus rings, derived from `accent_bg`.
    pub accent_fg: Color32,
    /// Discard and Delete.
    pub destructive_bg: Color32,
    /// The color both shadows are drawn in.
    pub shadow: Color32,
}

/// Corner radii in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// Dialogs, toasts and floating rails.
    pub window: u8,
    /// The corners of a top-level window (libadwaita's window radius), square when the
    /// window is maximized or full screen.
    pub toplevel: u8,
    /// Cards and popovers.
    pub card: u8,
    /// Buttons and entries.
    pub button: u8,
    /// Segmented control items.
    pub segment: u8,
    /// Swatch radius as a fraction of the swatch size.
    pub swatch_ratio: f32,
}

impl Radii {
    /// The radius of a square swatch `size` points wide.
    pub fn swatch(&self, size: f32) -> f32 {
        size * self.swatch_ratio
    }
}

/// Spacing in points, on a 4 px grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// The grid step.
    pub grid: f32,
    /// Padding inside panels.
    pub panel: f32,
    /// A card row.
    pub row: f32,
    /// A card row with a subtitle.
    pub row_subtitle: f32,
    /// Height of buttons, entries and other controls.
    pub control: f32,
}

/// Text sizes in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// Titles (bold).
    pub title: f32,
    /// Large titles (bold).
    pub title_large: f32,
    /// Body text and buttons.
    pub body: f32,
    /// Labels (medium, dim).
    pub label: f32,
    /// Captions (dim).
    pub caption: f32,
}

/// The two elevations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// Floating rails, OSD pills, popovers and the loupe.
    pub large: Shadow,
    /// Knobs and swatches.
    pub small: Shadow,
}

/// Every design token for one look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub scheme: Scheme,
    pub colors: Colors,
    pub radii: Radii,
    pub spacing: Spacing,
    pub type_scale: TypeScale,
    pub shadows: Shadows,
}

/// The libadwaita default accent (blue), for when the system gives none.
pub const ADWAITA_BLUE: Color32 = hex(0x3584e4ff);

/// `0xRRGGBBAA` as a color (straight alpha).
const fn hex(rgba: u32) -> Color32 {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

impl Tokens {
    /// The Adwaita tokens for `scheme`, with `accent` as the system accent color.
    pub fn adwaita(scheme: Scheme, accent: Color32) -> Tokens {
        let colors = match scheme {
            Scheme::Dark => Colors {
                window_bg: hex(0x222226ff),
                view_bg: hex(0x1b1b1eff),
                headerbar_bg: hex(0x2e2e32ff),
                sidebar_bg: hex(0x28282cff),
                card_bg: hex(0xffffff0f),
                card_bg_raised: hex(0xffffff17),
                popover_bg: hex(0x38383dff),
                segment_track_bg: hex(0xffffff14),
                segment_active_bg: hex(0x5e5e64ff),
                border: hex(0xffffff1a),
                fg: hex(0xffffffff),
                fg_dim: hex(0xffffff99),
                accent_bg: accent,
                accent_fg: accent_fg(accent, scheme),
                destructive_bg: hex(0xc01c28ff),
                shadow: hex(0x00000080),
            },
            Scheme::Light => Colors {
                window_bg: hex(0xfafafbff),
                view_bg: hex(0xffffffff),
                headerbar_bg: hex(0xffffffff),
                sidebar_bg: hex(0xebebedff),
                card_bg: hex(0xffffffff),
                card_bg_raised: hex(0xf4f4f5ff),
                popover_bg: hex(0xffffffff),
                segment_track_bg: hex(0x0000062a),
                segment_active_bg: hex(0xffffffff),
                border: hex(0x00000626),
                fg: hex(0x000006cc),
                fg_dim: hex(0x0000068c),
                accent_bg: accent,
                accent_fg: accent_fg(accent, scheme),
                destructive_bg: hex(0xe01b24ff),
                shadow: hex(0x00000033),
            },
        };
        Tokens {
            scheme,
            colors,
            radii: Radii {
                window: 14,
                toplevel: 12,
                card: 12,
                button: 8,
                segment: 7,
                swatch_ratio: 0.28,
            },
            spacing: Spacing {
                grid: 4.0,
                panel: 16.0,
                row: 46.0,
                row_subtitle: 56.0,
                control: 34.0,
            },
            type_scale: TypeScale {
                title: 15.0,
                title_large: 18.0,
                body: 13.0,
                label: 12.0,
                caption: 11.0,
            },
            shadows: Shadows {
                large: Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: colors.shadow,
                },
                small: Shadow {
                    offset: [0, 1],
                    blur: 3,
                    spread: 0,
                    color: colors.shadow,
                },
            },
        }
    }

    /// Every named color with its token name, in the order of docs/ux-guidelines.md §4.
    pub fn swatches(&self) -> [(&'static str, Color32); 16] {
        let c = &self.colors;
        [
            ("window_bg", c.window_bg),
            ("view_bg", c.view_bg),
            ("headerbar_bg", c.headerbar_bg),
            ("sidebar_bg", c.sidebar_bg),
            ("card_bg", c.card_bg),
            ("card_bg_raised", c.card_bg_raised),
            ("popover_bg", c.popover_bg),
            ("segment_track_bg", c.segment_track_bg),
            ("segment_active_bg", c.segment_active_bg),
            ("border", c.border),
            ("fg", c.fg),
            ("fg_dim", c.fg_dim),
            ("accent_bg", c.accent_bg),
            ("accent_fg", c.accent_fg),
            ("destructive_bg", c.destructive_bg),
            ("shadow", c.shadow),
        ]
    }

    /// The egui style these tokens describe, on top of egui's style for the scheme.
    pub fn style(&self) -> Style {
        let c = &self.colors;
        let r = &self.radii;
        let s = &self.spacing;
        let t = &self.type_scale;
        let mut style = Style::default();

        let button = CornerRadius::same(r.button);
        let v = &mut style.visuals;
        *v = match self.scheme {
            Scheme::Dark => egui::Visuals::dark(),
            Scheme::Light => egui::Visuals::light(),
        };
        v.override_text_color = None;
        v.weak_text_color = Some(c.fg_dim);
        v.hyperlink_color = c.accent_fg;
        v.panel_fill = c.window_bg;
        v.window_fill = c.popover_bg;
        v.window_stroke = Stroke::new(1.0, c.border);
        v.window_corner_radius = CornerRadius::same(r.window);
        v.menu_corner_radius = CornerRadius::same(r.card);
        v.window_shadow = self.shadows.large;
        v.popup_shadow = self.shadows.large;
        v.extreme_bg_color = c.view_bg;
        v.text_edit_bg_color = Some(c.card_bg);
        v.faint_bg_color = c.card_bg;
        v.code_bg_color = c.card_bg;
        // No warning or error tokens yet: errors read as destructive, warnings as accent.
        v.error_fg_color = c.destructive_bg;
        v.warn_fg_color = c.accent_fg;
        v.selection.bg_fill = c.accent_bg.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, c.fg);
        v.text_cursor.stroke = Stroke::new(2.0, c.accent_fg);

        // Buttons follow libadwaita: the foreground at 10%, 15% and 30% for rest, hover and
        // press, with no outline.
        let fg = Stroke::new(1.0, c.fg);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = c.card_bg;
        w.noninteractive.weak_bg_fill = c.card_bg;
        w.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
        w.noninteractive.fg_stroke = fg;
        w.noninteractive.corner_radius = CornerRadius::same(r.card);
        for (widget, alpha) in [
            (&mut w.inactive, 0.10),
            (&mut w.hovered, 0.15),
            (&mut w.active, 0.30),
            (&mut w.open, 0.30),
        ] {
            widget.bg_fill = c.fg.gamma_multiply(alpha);
            widget.weak_bg_fill = c.fg.gamma_multiply(alpha);
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = fg;
            widget.corner_radius = button;
            widget.expansion = 0.0;
        }

        let sp = &mut style.spacing;
        sp.item_spacing = Vec2::splat(2.0 * s.grid);
        sp.button_padding = Vec2::new(3.0 * s.grid, s.grid);
        sp.interact_size.y = s.control;
        sp.window_margin = Margin::same(s.panel as i8);
        sp.menu_margin = Margin::same((2.0 * s.grid) as i8);

        let sans = FontFamily::Proportional;
        style.text_styles = [
            (TextStyle::Small, FontId::new(t.caption, sans.clone())),
            (TextStyle::Body, FontId::new(t.body, sans.clone())),
            (TextStyle::Button, FontId::new(t.body, sans)),
            (TextStyle::Heading, FontId::new(t.title, fonts::bold())),
            (
                TextStyle::Monospace,
                FontId::new(t.body, FontFamily::Monospace),
            ),
            (label_style(), FontId::new(t.label, fonts::medium())),
            (
                title_large_style(),
                FontId::new(t.title_large, fonts::bold()),
            ),
        ]
        .into();
        style
    }
}

/// The text style for dim labels (12 medium).
pub fn label_style() -> TextStyle {
    TextStyle::Name("label".into())
}

/// The text style for large titles (18 bold).
pub fn title_large_style() -> TextStyle {
    TextStyle::Name("title-large".into())
}

/// Applies `tokens` to `ctx`: the style for its scheme, the theme, and the bundled fonts.
pub fn apply(ctx: &Context, tokens: &Tokens) {
    fonts::install(ctx);
    ctx.set_style_of(tokens.scheme.theme(), tokens.style());
    ctx.set_theme(tokens.scheme.theme());
}

/// libadwaita's accent text color: the accent with its OKLab lightness raised to at least
/// 0.85 on dark, or lowered to at most 0.5 on light, mapped back into sRGB.
pub fn accent_fg(accent: Color32, scheme: Scheme) -> Color32 {
    let [r, g, b, a] = accent.to_srgba_unmultiplied();
    let lab = Oklab::from(Color::from_rgba8(r, g, b, 255));
    let l = match scheme {
        Scheme::Dark => lab.l.max(0.85),
        Scheme::Light => lab.l.min(0.5),
    };
    let lch = Oklch::from(Oklab { l, ..lab });
    match map_oklch(lch, 1.0) {
        Ok(mapped) => {
            let [r, g, b, _] = mapped.color.to_rgba8();
            Color32::from_rgba_unmultiplied(r, g, b, a)
        }
        Err(_) => accent,
    }
}
