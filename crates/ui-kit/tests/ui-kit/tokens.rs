//! Tokens: the swatch sheet snapshot in dark and light, the accent derivation and the egui
//! style mapping.

use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Vec2};
use shade_ui_kit::testing::{TestError, TestUi};
use shade_ui_kit::tokens::{ADWAITA_BLUE, accent_fg, label_style, title_large_style};
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

/// Every color token as a labelled swatch, then each text style and a button.
fn swatch_sheet(tokens: Tokens) -> impl FnMut(&mut egui::Ui) {
    move |ui| {
        let c = &tokens.colors;
        ui.label(RichText::new("Design tokens").text_style(title_large_style()));
        for (name, color) in tokens.swatches() {
            ui.horizontal(|ui| {
                let size = Vec2::splat(tokens.spacing.grid * 6.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let radius = CornerRadius::from(tokens.radii.swatch(size.x));
                ui.painter().rect_filled(rect, radius, color);
                ui.painter().rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0, c.border),
                    egui::StrokeKind::Inside,
                );
                ui.label(name);
                let [r, g, b, a] = color.to_srgba_unmultiplied();
                ui.monospace(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"));
            });
        }
        ui.heading("Title");
        ui.label("Body text");
        ui.label(
            RichText::new("LABEL")
                .text_style(label_style())
                .color(c.fg_dim),
        );
        ui.small("Caption");
        let _ = ui.button("Button");
    }
}

fn sheet(scheme: Scheme) -> Result<TestUi<'static>, TestError> {
    let tokens = Tokens::adwaita(scheme, ADWAITA_BLUE);
    TestUi::new(tokens, Vec2::new(320.0, 880.0), swatch_sheet(tokens))
}

#[test]
fn swatch_sheet_matches_dark_baseline() {
    let mut ui = sheet(Scheme::Dark).unwrap();
    assert!(ui.has("window_bg") && ui.has("destructive_bg"));
    let image = ui.render().unwrap();
    assert_snapshot!("tokens-dark", &image);
}

#[test]
fn swatch_sheet_matches_light_baseline() {
    let mut ui = sheet(Scheme::Light).unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!("tokens-light", &image);
}

#[test]
fn dark_and_light_render_differently() {
    let dark = sheet(Scheme::Dark).unwrap().render().unwrap();
    let light = sheet(Scheme::Light).unwrap().render().unwrap();
    assert!(shade_ui_kit::testing::compare(&dark, &light).is_err());
}

#[test]
fn every_named_token_is_distinct_per_scheme() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let swatches = Tokens::adwaita(scheme, ADWAITA_BLUE).swatches();
        let mut names: Vec<&str> = swatches.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), swatches.len());
    }
}

// The accents below stand in for what the system reports; they are inputs, not UI colors.

#[test]
fn accent_is_an_input() {
    let green = Color32::from_rgb(0x3a, 0x94, 0x4a);
    for scheme in [Scheme::Dark, Scheme::Light] {
        let tokens = Tokens::adwaita(scheme, green);
        assert_eq!(tokens.colors.accent_bg, green);
        assert_eq!(tokens.colors.accent_fg, accent_fg(green, scheme));
        assert_ne!(
            tokens.colors.accent_fg,
            Tokens::adwaita(scheme, ADWAITA_BLUE).colors.accent_fg
        );
    }
}

/// OKLab lightness of an opaque color.
fn lightness(c: Color32) -> f64 {
    shade_color::Oklab::from(shade_core::Color::from_rgba8(c.r(), c.g(), c.b(), 255)).l
}

#[test]
fn accent_fg_follows_libadwaita() {
    // libadwaita's --standalone-color-oklab: max(l, 0.85) on dark, min(l, 0.5) on light.
    let dark = accent_fg(ADWAITA_BLUE, Scheme::Dark);
    assert!((lightness(dark) - 0.85).abs() < 0.01, "{dark:?}");
    let light = accent_fg(ADWAITA_BLUE, Scheme::Light);
    assert!((lightness(light) - 0.5).abs() < 0.01, "{light:?}");
    // libadwaita's light accent text for blue is #0461be.
    let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
    assert!(
        near(light.r(), 0x04) && near(light.g(), 0x61) && near(light.b(), 0xbe),
        "{light:?}"
    );
    // An accent already bright enough (dark) or dark enough (light) is kept.
    let pale = Color32::from_rgb(0xc0, 0xe0, 0xff);
    assert_eq!(accent_fg(pale, Scheme::Dark), pale);
    let deep = Color32::from_rgb(0x10, 0x20, 0x60);
    assert_eq!(accent_fg(deep, Scheme::Light), deep);
}

#[test]
fn style_reads_the_tokens() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let t = Tokens::adwaita(scheme, ADWAITA_BLUE);
        let style = t.style();
        let v = &style.visuals;
        assert_eq!(v.dark_mode, scheme == Scheme::Dark);
        assert_eq!(v.panel_fill, t.colors.window_bg);
        assert_eq!(v.window_fill, t.colors.popover_bg);
        assert_eq!(v.extreme_bg_color, t.colors.view_bg);
        assert_eq!(v.hyperlink_color, t.colors.accent_fg);
        assert_eq!(v.weak_text_color, Some(t.colors.fg_dim));
        assert_eq!(v.widgets.noninteractive.fg_stroke.color, t.colors.fg);
        assert_eq!(v.widgets.noninteractive.bg_stroke.color, t.colors.border);
        assert_eq!(
            v.widgets.inactive.corner_radius,
            CornerRadius::same(t.radii.button)
        );
        assert_eq!(v.window_shadow, t.shadows.large);
        assert_eq!(v.window_corner_radius, CornerRadius::same(t.radii.window));
        assert_eq!(style.spacing.interact_size.y, t.spacing.control);
        let body = &style.text_styles[&egui::TextStyle::Body];
        assert_eq!(body.size, t.type_scale.body);
        assert_eq!(
            style.text_styles[&title_large_style()].size,
            t.type_scale.title_large
        );
    }
}

#[test]
fn apply_sets_the_scheme_and_fonts() {
    let ctx = egui::Context::default();
    let tokens = Tokens::adwaita(Scheme::Light, ADWAITA_BLUE);
    shade_ui_kit::apply(&ctx, &tokens);
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    assert_eq!(ctx.theme(), egui::Theme::Light);
    assert_eq!(
        ctx.global_style().visuals.panel_fill,
        tokens.colors.window_bg
    );
    let families = ctx.fonts(|f| f.families());
    assert!(
        families.contains(&shade_ui_kit::fonts::bold()),
        "{families:?}"
    );
}

/// `top` over the opaque `bottom`, blended in gamma space as egui paints.
fn over(top: Color32, bottom: Color32) -> Color32 {
    let a = f32::from(top.a()) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) + f32::from(b) * (1.0 - a)).round() as u8;
    Color32::from_rgb(
        mix(top.r(), bottom.r()),
        mix(top.g(), bottom.g()),
        mix(top.b(), bottom.b()),
    )
}

/// WCAG contrast ratio of two opaque colors.
fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let l = egui::Rgba::from(c);
        0.2126 * l.r() + 0.7152 * l.g() + 0.0722 * l.b()
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn active_segment_stands_out_from_its_track() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let c = Tokens::adwaita(scheme, ADWAITA_BLUE).colors;
        for surface in [c.window_bg, c.headerbar_bg, c.sidebar_bg, c.popover_bg] {
            let track = over(c.segment_track_bg, surface);
            let active = over(c.segment_active_bg, track);
            let ratio = contrast(active, track);
            assert!(
                ratio >= 1.4,
                "{scheme:?}: active segment {active:?} on track {track:?} is only {ratio:.2}:1"
            );
            // The label on the raised fill stays easy to read.
            assert!(contrast(over(c.fg, active), active) >= 4.5);
        }
    }
}
