//! Preferences widgets: the dialog snapshot in dark and light (the ruler settings mockup, with
//! a color popover open), the row metrics, and each row's keyboard use.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui::{Key, Modifiers, Popup, Vec2};
use egui_kittest::kittest::NodeT;
use shade_core::Color;
use shade_ui_kit::testing::{TestError, TestUi};
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::widgets::color_button::{self, HEX_ENTRY, parse_hex};
use shade_ui_kit::widgets::prefs;
use shade_ui_kit::widgets::swatch::SwatchItem;
use shade_ui_kit::widgets::{Button, Group, Number, PrefRow, PrefsDialog};
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

const FONTS: [&str; 3] = ["Adwaita Sans 11", "Adwaita Mono 11", "Cantarell 11"];

/// The palette the color buttons offer.
fn palette() -> Vec<SwatchItem<'static>> {
    [
        (0xff, 0xff, 0xff, "White"),
        (0x00, 0x00, 0x00, "Black"),
        (0xf6, 0xd3, 0x2d, "Yellow"),
        (0x35, 0x84, 0xe4, "Blue"),
        (0x2e, 0xc2, 0x7e, "Green"),
        (0xe0, 0x1b, 0x24, "Red"),
        (0x91, 0x41, 0xac, "Purple"),
        (0x77, 0x76, 0x7b, "Gray"),
    ]
    .into_iter()
    .map(|(r, g, b, name)| SwatchItem {
        color: Color::from_rgba8(r, g, b, 255),
        name: Some(name),
    })
    .collect()
}

/// The values the dialog edits, and what it reported.
struct State {
    page: usize,
    background: Color,
    ticks: Color,
    opacity: f64,
    thickness: f64,
    font: usize,
    readout: bool,
    both_edges: bool,
    remember: bool,
    on_top: bool,
    readout_color: Color,
    preset: Option<&'static str>,
    changed: Vec<String>,
    close: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            page: 0,
            background: Color::WHITE,
            ticks: Color::BLACK,
            opacity: 0.85,
            thickness: 40.0,
            font: 0,
            readout: true,
            both_edges: true,
            remember: true,
            on_top: false,
            readout_color: Color::from_rgba8(0x35, 0x84, 0xe4, 255),
            preset: None,
            changed: Vec::new(),
            close: false,
        }
    }
}

fn tokens(scheme: Scheme) -> Tokens {
    Tokens::adwaita(scheme, ADWAITA_BLUE)
}

fn opacity() -> Number {
    Number::new(0.0, 1.0).step(0.05).scale(100.0).suffix("%")
}

fn thickness() -> Number {
    Number::new(16.0, 200.0).suffix(" px")
}

/// The ruler settings dialog of the mockup. `pages` adds a second page; `open_popover` opens
/// the "Ticks and numbers" color popover on the first frame.
fn settings(
    tokens: Tokens,
    state: Rc<RefCell<State>>,
    pages: bool,
    open_popover: bool,
) -> impl FnMut(&mut egui::Ui) {
    let first = Cell::new(open_popover);
    let palette = palette();
    let mut dialog = PrefsDialog::new("ruler-settings-test", "Ruler Settings");
    if pages {
        dialog = dialog.pages(&["Ruler", "Window"]);
    }
    move |ui| {
        let t = &tokens;
        let _ = ui.add(Button::new(t, "Behind"));
        let mut s = state.borrow_mut();
        let s = &mut *s;
        if s.close {
            return;
        }
        let mut page = s.page;
        let out = dialog.show(t, ui.ctx(), &mut page, |ui, page| {
            let mut changed = Vec::new();
            let mut note = |r: egui::Response, what: &str| {
                if r.changed() {
                    changed.push(what.to_string());
                }
            };
            if !pages || page == 0 {
                Group::new(t).title("Presets").show_custom(ui, |ui| {
                    ui.horizontal(|ui| {
                        for name in ["Paper", "Ink", "Highlighter", "Glass"] {
                            if ui.add(Button::new(t, name).min_width(116.0)).clicked() {
                                s.preset = Some(name);
                            }
                        }
                    });
                });
                Group::new(t).title("Appearance").show(ui, |rows| {
                    note(
                        rows.row(PrefRow::new("Background").color(&mut s.background, &palette)),
                        "background",
                    );
                    note(
                        rows.row(PrefRow::new("Ticks and numbers").color(&mut s.ticks, &palette)),
                        "ticks",
                    );
                    note(
                        rows.row(
                            PrefRow::new("Background opacity").slider(&mut s.opacity, opacity()),
                        ),
                        "opacity",
                    );
                    note(
                        rows.row(PrefRow::new("Thickness").spin(&mut s.thickness, thickness())),
                        "thickness",
                    );
                    note(
                        rows.row(PrefRow::new("Font").combo(&mut s.font, &FONTS)),
                        "font",
                    );
                });
            }
            if !pages || page == 1 {
                Group::new(t).title("Behavior").show(ui, |rows| {
                    note(
                        rows.row(PrefRow::new("Show cursor readout").switch(&mut s.readout)),
                        "readout",
                    );
                    note(
                        rows.row(PrefRow::new("Ticks on both edges").switch(&mut s.both_edges)),
                        "both_edges",
                    );
                    note(
                        rows.row(
                            PrefRow::new("Remember position and length").switch(&mut s.remember),
                        ),
                        "remember",
                    );
                    note(
                        rows.row(
                            PrefRow::new("Ask GNOME to keep it on top")
                                .subtitle("Opens the window menu")
                                .switch(&mut s.on_top),
                        ),
                        "on_top",
                    );
                    // Last, so its popover opens below the dialog in the snapshot and hides
                    // no other row.
                    let readout = rows
                        .row(PrefRow::new("Readout color").color(&mut s.readout_color, &palette));
                    if first.replace(false) {
                        Popup::open_id(ui_ctx(&readout), Popup::default_response_id(&readout));
                    }
                    note(readout, "readout_color");
                });
            }
            changed
        });
        s.page = page;
        s.changed.extend(out.inner);
        s.close |= out.close;
    }
}

fn ui_ctx(r: &egui::Response) -> &egui::Context {
    &r.ctx
}

fn open_with(
    scheme: Scheme,
    pages: bool,
    open_popover: bool,
) -> Result<(TestUi<'static>, Rc<RefCell<State>>), TestError> {
    let state = Rc::new(RefCell::new(State::default()));
    let t = tokens(scheme);
    let ui = TestUi::new(
        t,
        Vec2::new(640.0, 1000.0),
        settings(t, Rc::clone(&state), pages, open_popover),
    )?;
    Ok((ui, state))
}

fn open() -> Result<(TestUi<'static>, Rc<RefCell<State>>), TestError> {
    open_with(Scheme::Dark, false, false)
}

/// Focuses the widget labelled `label` and runs.
fn focus(ui: &mut TestUi<'_>, label: &str) -> Result<(), TestError> {
    ui.get(label)?.focus();
    ui.run()
}

fn key(ui: &mut TestUi<'_>, key: Key) -> Result<(), TestError> {
    ui.press_key(Modifiers::NONE, key)
}

fn value(ui: &TestUi<'_>, label: &str) -> Option<String> {
    ui.get(label).ok().and_then(|n| n.value())
}

// Snapshots.

#[test]
fn prefs_match_dark_baseline() {
    let (mut ui, _) = open_with(Scheme::Dark, false, true).unwrap();
    assert!(
        ui.has(HEX_ENTRY),
        "the color popover is open in the snapshot"
    );
    let image = ui.render().unwrap();
    assert_snapshot!("prefs-dark", &image);
}

#[test]
fn prefs_match_light_baseline() {
    let (mut ui, _) = open_with(Scheme::Light, false, true).unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!("prefs-light", &image);
}

// Metrics.

#[test]
fn rows_and_controls_follow_the_guidelines() {
    let t = tokens(Scheme::Dark);
    let m = prefs::metrics(&t);
    assert_eq!((m.width, m.header, m.padding), (560.0, 48.0, 24.0));
    assert_eq!((m.knob, m.track), (20.0, 6.0));
    assert_eq!(color_button::metrics(&t).size, 30.0);

    let (ui, _) = open().unwrap();
    let size = |label: &str| ui.get(label).unwrap().rect().size();
    assert_eq!(size("Thickness").y, 34.0);
    assert_eq!(size("Font").y, 34.0);
    assert_eq!(size("Background opacity").y, 34.0);
    assert_eq!(size("Background"), Vec2::splat(30.0));
    assert_eq!(size("Show cursor readout"), Vec2::new(46.0, 26.0));
    // Controls sit at the end of their row, 12 px in, on one right edge.
    let ends: Vec<f32> = ["Background", "Thickness", "Font", "Background opacity"]
        .into_iter()
        .map(|l| ui.get(l).unwrap().rect().max.x)
        .collect();
    assert!(ends.windows(2).all(|w| w[0] == w[1]), "{ends:?}");
    let dialog_right = 320.0 + 280.0;
    assert_eq!(ends[0], dialog_right - 24.0 - 12.0);
}

#[test]
fn values_and_subtitles_are_exposed() {
    let (ui, _) = open().unwrap();
    assert!(ui.has("Ruler Settings") && ui.has("Appearance") && ui.has("Behavior"));
    assert_eq!(value(&ui, "Background").as_deref(), Some("#FFFFFF"));
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("40 px"));
    assert_eq!(value(&ui, "Background opacity").as_deref(), Some("85%"));
    assert_eq!(value(&ui, "Font").as_deref(), Some("Adwaita Sans 11"));
    let on_top = ui.get("Ask GNOME to keep it on top").unwrap();
    assert_eq!(on_top.accesskit_node().role(), egui::Role::Switch);
    assert_eq!(
        on_top.accesskit_node().description().as_deref(),
        Some("Opens the window menu")
    );
    assert_eq!(
        ui.get("Thickness").unwrap().accesskit_node().role(),
        egui::Role::SpinButton
    );
    assert_eq!(
        ui.get("Background opacity")
            .unwrap()
            .accesskit_node()
            .role(),
        egui::Role::Slider
    );
}

// Keyboard use, one row type at a time.

#[test]
fn switch_row_toggles_by_click_space_and_enter() {
    let (mut ui, s) = open().unwrap();
    ui.click("Ask GNOME to keep it on top").unwrap();
    assert!(s.borrow().on_top);
    focus(&mut ui, "Show cursor readout").unwrap();
    key(&mut ui, Key::Space).unwrap();
    assert!(!s.borrow().readout);
    key(&mut ui, Key::Enter).unwrap();
    assert!(s.borrow().readout);
    assert_eq!(s.borrow().changed, ["on_top", "readout", "readout"]);
}

#[test]
fn spin_row_takes_typed_numbers_and_steps_with_arrows() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Thickness").unwrap();
    key(&mut ui, Key::ArrowUp).unwrap();
    assert_eq!(s.borrow().thickness, 41.0);
    key(&mut ui, Key::PageDown).unwrap();
    assert_eq!(s.borrow().thickness, 31.0);
    key(&mut ui, Key::ArrowDown).unwrap();
    assert_eq!(s.borrow().thickness, 30.0);
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("30 px"));

    // Typed text commits on Enter, with or without the suffix.
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text("Thickness", "64").unwrap();
    assert_eq!(s.borrow().thickness, 30.0, "nothing changes while typing");
    let reported = s.borrow().changed.len();
    assert_eq!(reported, 3, "three steps reported, no keystroke");
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(s.borrow().thickness, 64.0);
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("64 px"));
    assert_eq!(s.borrow().changed.len(), 4, "the commit reports once");

    // Out of range clamps; text that is not a number puts the old value back.
    focus(&mut ui, "Thickness").unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text("Thickness", "999 px").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(s.borrow().thickness, 200.0);
    focus(&mut ui, "Thickness").unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text("Thickness", "wide").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(s.borrow().thickness, 200.0);
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("200 px"));
    assert!(
        !s.borrow().close,
        "Enter in the entry does not close the dialog"
    );
}

#[test]
fn leaving_an_untouched_spin_entry_keeps_a_finer_value() {
    let (mut ui, s) = open().unwrap();
    s.borrow_mut().thickness = 40.4;
    ui.run().unwrap();
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("40 px"));
    focus(&mut ui, "Thickness").unwrap();
    focus(&mut ui, "Font").unwrap();
    assert_eq!(s.borrow().thickness, 40.4);
    assert!(s.borrow().changed.is_empty());
}

#[test]
fn spin_text_and_enter_in_one_frame_commit_together() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Thickness").unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.run().unwrap();
    // Both arrive in one frame.
    ui.harness().event(egui::Event::Text("72".into()));
    ui.harness().event(egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    ui.step();
    ui.run().unwrap();
    assert_eq!(s.borrow().thickness, 72.0);
}

#[test]
fn moving_focus_away_commits_typed_spin_text() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Thickness").unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text("Thickness", "64").unwrap();
    focus(&mut ui, "Font").unwrap();
    assert_eq!(s.borrow().thickness, 64.0);
    assert_eq!(value(&ui, "Thickness").as_deref(), Some("64 px"));
}

#[test]
fn slider_row_steps_with_arrows_page_keys_home_and_end() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Background opacity").unwrap();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    key(&mut ui, Key::ArrowRight).unwrap();
    assert!(close(s.borrow().opacity, 0.90));
    key(&mut ui, Key::ArrowLeft).unwrap();
    key(&mut ui, Key::ArrowDown).unwrap();
    assert!(close(s.borrow().opacity, 0.80));
    key(&mut ui, Key::PageDown).unwrap();
    assert!(close(s.borrow().opacity, 0.30));
    key(&mut ui, Key::End).unwrap();
    assert!(close(s.borrow().opacity, 1.0));
    assert_eq!(value(&ui, "Background opacity").as_deref(), Some("100%"));
    key(&mut ui, Key::Home).unwrap();
    assert!(close(s.borrow().opacity, 0.0));
    key(&mut ui, Key::PageUp).unwrap();
    assert!(close(s.borrow().opacity, 0.50));
}

#[test]
fn slider_row_follows_a_click_on_the_track() {
    let (mut ui, s) = open().unwrap();
    let rect = ui.get("Background opacity").unwrap().rect();
    let t = tokens(Scheme::Dark);
    let m = prefs::metrics(&t);
    // The far left of the track is the minimum.
    let pos = egui::pos2(rect.min.x + 2.0, rect.center().y);
    ui.harness().hover_at(pos);
    ui.harness().event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    ui.harness().event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    ui.run().unwrap();
    assert_eq!(s.borrow().opacity, 0.0);
    assert!(
        m.slider_width < rect.width(),
        "the value sits beside the track"
    );
}

#[test]
fn combo_row_opens_with_enter_and_picks() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Font").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert!(ui.has("Cantarell 11"), "Enter opens the list");
    ui.click("Adwaita Mono 11").unwrap();
    assert_eq!(s.borrow().font, 1);
    assert!(!ui.has("Cantarell 11"));
    assert_eq!(value(&ui, "Font").as_deref(), Some("Adwaita Mono 11"));
    // Esc closes the list and leaves the dialog open.
    focus(&mut ui, "Font").unwrap();
    key(&mut ui, Key::Space).unwrap();
    assert!(ui.has("Cantarell 11"));
    key(&mut ui, Key::Escape).unwrap();
    assert!(!ui.has("Cantarell 11"));
    assert!(!s.borrow().close);
}

#[test]
fn color_row_takes_a_typed_hex() {
    let (mut ui, s) = open().unwrap();
    focus(&mut ui, "Background").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert!(ui.has(HEX_ENTRY), "Enter opens the popover");
    assert!(
        ui.get(HEX_ENTRY).unwrap().is_focused(),
        "the hex entry takes focus"
    );
    assert_eq!(value(&ui, HEX_ENTRY).as_deref(), Some("#FFFFFF"));
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text(HEX_ENTRY, "#F6D32D").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(
        s.borrow().background,
        Color::from_rgba8(0xf6, 0xd3, 0x2d, 255)
    );
    assert!(!ui.has(HEX_ENTRY), "a set color closes the popover");
    assert!(ui.get("Background").unwrap().is_focused(), "focus returns");
    assert_eq!(value(&ui, "Background").as_deref(), Some("#F6D32D"));
    assert_eq!(s.borrow().changed, ["background"]);
}

#[test]
fn color_row_keeps_the_popover_open_on_bad_text() {
    let (mut ui, s) = open().unwrap();
    ui.click("Ticks and numbers").unwrap();
    ui.run().unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text(HEX_ENTRY, "not a color").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert!(ui.has(HEX_ENTRY));
    assert_eq!(s.borrow().ticks, Color::BLACK);
    assert_eq!(
        ui.get(HEX_ENTRY).unwrap().accesskit_node().data().invalid(),
        Some(egui::accesskit::Invalid::True)
    );
    // Esc closes the popover with no change, and only the popover.
    key(&mut ui, Key::Escape).unwrap();
    assert!(!ui.has(HEX_ENTRY));
    assert_eq!(s.borrow().ticks, Color::BLACK);
    assert!(!s.borrow().close);
    // Reopening starts from the current color again.
    ui.click("Ticks and numbers").unwrap();
    ui.run().unwrap();
    assert_eq!(value(&ui, HEX_ENTRY).as_deref(), Some("#000000"));
}

#[test]
fn color_row_picks_a_palette_swatch() {
    let (mut ui, s) = open().unwrap();
    ui.click("Ticks and numbers").unwrap();
    assert_eq!(
        ui.get("Black").unwrap().accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the current color is marked"
    );
    // Shift+Tab from the hex entry reaches the swatches; Enter picks one.
    focus(&mut ui, "Red").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(s.borrow().ticks, Color::from_rgba8(0xe0, 0x1b, 0x24, 255));
    assert!(!ui.has(HEX_ENTRY));
    ui.click("Ticks and numbers").unwrap();
    ui.click("Blue").unwrap();
    assert_eq!(s.borrow().ticks, Color::from_rgba8(0x35, 0x84, 0xe4, 255));
    assert_eq!(s.borrow().changed, ["ticks", "ticks"]);
}

// The dialog.

#[test]
fn esc_and_the_close_button_ask_to_close() {
    let (mut ui, s) = open().unwrap();
    ui.click("Behind").unwrap();
    assert!(!s.borrow().close, "the window behind is blocked");
    key(&mut ui, Key::Escape).unwrap();
    assert!(s.borrow().close);
    assert!(!ui.has("Ruler Settings"));

    let (mut ui, s) = open().unwrap();
    ui.click("Close").unwrap();
    assert!(s.borrow().close);
}

#[test]
fn pages_get_a_switcher_in_the_header() {
    let (mut ui, s) = open_with(Scheme::Dark, true, false).unwrap();
    assert!(!ui.has("Ruler Settings"), "the switcher replaces the title");
    assert!(ui.has("Thickness") && !ui.has("Show cursor readout"));
    ui.click("Window").unwrap();
    assert_eq!(s.borrow().page, 1);
    assert!(!ui.has("Thickness") && ui.has("Show cursor readout"));
    // The switcher takes arrow keys like any segmented control.
    focus(&mut ui, "Window").unwrap();
    key(&mut ui, Key::ArrowLeft).unwrap();
    assert_eq!(s.borrow().page, 0);
}

#[test]
fn custom_group_content_reports_through() {
    let (mut ui, s) = open().unwrap();
    ui.click("Highlighter").unwrap();
    assert_eq!(s.borrow().preset, Some("Highlighter"));
}

// Numbers and parsing.

#[test]
fn numbers_format_parse_and_clamp() {
    let o = opacity();
    assert_eq!(o.format(0.85), "85%");
    assert_eq!(o.parse("40%"), Some(0.40));
    assert_eq!(o.parse(" 40 "), Some(0.40));
    assert_eq!(o.parse("140"), Some(1.0));
    assert_eq!(o.parse("abc"), None);
    assert_eq!(o.parse("NaN"), None);
    assert_eq!(o.parse("inf"), None);
    let px = thickness();
    assert_eq!(px.format(40.0), "40 px");
    assert_eq!(px.parse("48 px"), Some(48.0));
    assert_eq!(px.parse("48px"), Some(48.0));
    assert_eq!(px.parse("2"), Some(16.0));
    assert_eq!(px.stepped(199.0, 10.0), 200.0);
    assert_eq!(px.clamp(f64::NAN), 16.0);
    let reversed = Number::new(10.0, 0.0).decimals(1).step(-1.0);
    assert_eq!(
        (reversed.min, reversed.max, reversed.step),
        (0.0, 10.0, 1.0)
    );
    assert_eq!(reversed.format(2.25), "2.2");
}

#[test]
fn hex_entry_accepts_what_the_color_parser_does() {
    let red = Some(Color::from_rgba8(255, 0, 0, 255));
    assert_eq!(parse_hex("#ff0000"), red);
    assert_eq!(parse_hex("FF0000"), red);
    assert_eq!(parse_hex("rgb(255, 0, 0)"), red);
    assert_eq!(parse_hex("zzz"), None);
    assert_eq!(parse_hex(""), None);
}
