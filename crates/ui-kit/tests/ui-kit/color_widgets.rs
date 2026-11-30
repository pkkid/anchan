//! Color widgets: the sheet snapshot (sliders for every model, swatches, pills) in dark and
//! light, and what the slider, swatches and OSD pill report when used.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RichText, Vec2};
use shade_color::{Model, ModelColor};
use shade_core::Color;
use shade_ui_kit::testing::{TestError, TestUi};
use shade_ui_kit::tokens::{ADWAITA_BLUE, label_style};
use shade_ui_kit::widgets::Icon;
use shade_ui_kit::widgets::pill::{Hint, HintBar, OsdButton, OsdPill, ValuePill};
use shade_ui_kit::widgets::slider::{ColorSlider, SliderChannel, SliderEvent};
use shade_ui_kit::widgets::swatch::{
    Swatch, SwatchDrop, SwatchGrid, SwatchItem, SwatchShape, SwatchStrip,
};
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

// The colors below are user content shown by the widgets, not UI colors.
fn shade_blue() -> Color {
    Color::from_rgba8(0x35, 0x84, 0xe4, 0xff)
}

fn palette() -> Vec<Color> {
    [
        0x1e1e2eff_u32,
        0xf6f5f4ff,
        0x3584e4ff,
        0xe01b24ff,
        0xf6d32dff,
        0x33d17aff,
        0x9141acff,
        0xff7800ff,
        0x99c1f180,
    ]
    .iter()
    .map(|v| {
        let [r, g, b, a] = v.to_be_bytes();
        Color::from_rgba8(r, g, b, a)
    })
    .collect()
}

const OSD: [&[OsdButton<'static>]; 2] = [
    &[
        OsdButton {
            id: "zoom-out",
            icon: Icon::ZoomOut,
            label: "Zoom Out",
            active: false,
        },
        OsdButton {
            id: "zoom-in",
            icon: Icon::ZoomIn,
            label: "Zoom In",
            active: false,
        },
    ],
    &[OsdButton {
        id: "fit",
        icon: Icon::ZoomFit,
        label: "Fit",
        active: true,
    }],
];

const HINTS: [Hint<'static>; 3] = [
    Hint {
        keys: &["Enter"],
        verb: "pick",
    },
    Hint {
        keys: &["Ctrl", "Click"],
        verb: "multi-pick",
    },
    Hint {
        keys: &["Esc"],
        verb: "cancel",
    },
];

/// Sliders for every model (Shade Blue at 80% alpha), then swatches and pills.
fn color_sheet(tokens: Tokens) -> impl FnMut(&mut egui::Ui) {
    let base = Color::from_rgba8(0x35, 0x84, 0xe4, 0xcc);
    let colors = palette();
    move |ui| {
        let t = &tokens;
        ui.horizontal_top(|ui| {
            for half in [&Model::ALL[..3], &Model::ALL[3..]] {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    for &model in half {
                        ui.label(
                            RichText::new(format!("{model:?}").to_uppercase())
                                .text_style(label_style())
                                .color(t.colors.fg_dim),
                        );
                        let color = ModelColor::from_color(model, base);
                        for channel in SliderChannel::all(model) {
                            let _ = ColorSlider::new(t, color, channel)
                                .id_salt(model_name(model))
                                .show(ui);
                        }
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            let _ = Swatch::new(t, shade_blue())
                .name(Some("Shade Blue"))
                .show(ui);
            let _ = Swatch::new(t, shade_blue()).selected(true).show(ui);
            let _ = Swatch::new(t, shade_blue())
                .shape(SwatchShape::Round)
                .show(ui);
            let _ = Swatch::new(t, colors[8]).size(40.0).show(ui);
        });
        let items: Vec<SwatchItem<'_>> = colors
            .iter()
            .map(|&color| SwatchItem { color, name: None })
            .collect();
        let _ = SwatchStrip::new(t, &items).selected(Some(2)).show(ui);
        let _ = SwatchGrid::new(t, &items[..5], 3)
            .shape(SwatchShape::Round)
            .size(24.0)
            .show(ui);
        let _ = ValuePill::new(t, "#3584E4")
            .color(Some(shade_blue()))
            .show(ui);
        let _ = HintBar::new(t, &HINTS).show(ui);
        let _ = OsdPill::new(t, &OSD).show(ui);
    }
}

fn model_name(model: Model) -> &'static str {
    match model {
        Model::Rgb => "rgb",
        Model::Hsl => "hsl",
        Model::Hsv => "hsv",
        Model::Cmyk => "cmyk",
        Model::Oklab => "oklab",
        Model::Oklch => "oklch",
    }
}

fn sheet(scheme: Scheme) -> Result<TestUi<'static>, TestError> {
    let tokens = Tokens::adwaita(scheme, ADWAITA_BLUE);
    TestUi::new(tokens, Vec2::new(640.0, 940.0), color_sheet(tokens))
}

#[test]
fn color_sheet_matches_dark_baseline() {
    let mut ui = sheet(Scheme::Dark).unwrap();
    for label in ["Red", "Cyan", "Chroma", "Green-red", "Red value"] {
        assert!(ui.has(label), "{label}");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("color-widgets-dark", &image);
}

#[test]
fn color_sheet_matches_light_baseline() {
    let mut ui = sheet(Scheme::Light).unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!("color-widgets-light", &image);
}

/// A UI with one RGB slider for `channel` of Shade Blue; returns it and the events it saw.
type Events = Rc<RefCell<Vec<SliderEvent>>>;

fn one_slider(channel: SliderChannel) -> Result<(TestUi<'static>, Events), TestError> {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    let color = ModelColor::from_color(Model::Rgb, shade_blue());
    let ui = TestUi::new(tokens, Vec2::new(320.0, 60.0), move |ui| {
        let out = ColorSlider::new(&tokens, color, channel).show(ui);
        seen.borrow_mut().extend(out.events);
    })?;
    Ok((ui, events))
}

/// The track's x for a value in `0..=1`, as the widget lays it out.
fn track_x(ui: &TestUi<'_>, label: &str, f: f32) -> Result<(f32, f32), TestError> {
    let rect = ui.get(label)?.rect();
    let r = 7.0;
    Ok((
        rect.left() + r + (rect.width() - 2.0 * r) * f,
        rect.center().y,
    ))
}

fn press(ui: &mut TestUi<'_>, pos: Pos2, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

fn values(events: &[SliderEvent]) -> Vec<(f64, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            SliderEvent::Value { value, locked } => Some((*value, *locked)),
            _ => None,
        })
        .collect()
}

fn drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2, shift: bool) -> Result<(), TestError> {
    if shift {
        ui.harness()
            .event(Event::ModifiersChanged(Modifiers::SHIFT));
    }
    ui.harness().hover_at(from);
    press(ui, from, true);
    ui.step();
    for k in 1..=4 {
        let p = from + (to - from) * (k as f32 / 4.0);
        ui.harness().hover_at(p);
        ui.step();
    }
    press(ui, to, false);
    ui.step();
    if shift {
        ui.harness().event(Event::ModifiersChanged(Modifiers::NONE));
    }
    ui.run()
}

#[test]
fn a_drag_reports_start_values_and_end() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let (x0, y) = track_x(&ui, "Red", 0.5).unwrap();
    let (x1, _) = track_x(&ui, "Red", 0.9).unwrap();
    drag(&mut ui, Pos2::new(x0, y), Pos2::new(x1, y), false).unwrap();
    let ev = events.borrow().clone();
    assert_eq!(ev.first(), Some(&SliderEvent::DragStart), "{ev:?}");
    assert_eq!(ev.last(), Some(&SliderEvent::DragEnd), "{ev:?}");
    assert_eq!(
        ev.iter().filter(|e| **e == SliderEvent::DragStart).count(),
        1
    );
    let v = values(&ev);
    assert!(v.len() >= 2, "{ev:?}");
    assert!(v.windows(2).all(|w| w[1].0 >= w[0].0), "{v:?}");
    let last = v.last().unwrap().0;
    assert!((last - 0.9).abs() < 0.01, "{last}");
    assert!(v.iter().all(|(_, locked)| !locked));
}

#[test]
fn shift_drag_reports_the_lock() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(1)).unwrap();
    let (x0, y) = track_x(&ui, "Green", 0.2).unwrap();
    let (x1, _) = track_x(&ui, "Green", 0.6).unwrap();
    drag(&mut ui, Pos2::new(x0, y), Pos2::new(x1, y), true).unwrap();
    let v = values(&events.borrow());
    assert!(!v.is_empty());
    assert!(v.iter().all(|(_, locked)| *locked), "{v:?}");
}

#[test]
fn double_click_on_the_knob_reports_reset() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let (x, y) = track_x(&ui, "Red", 53.0 / 255.0).unwrap();
    let knob = Pos2::new(x, y);
    ui.harness().hover_at(knob);
    ui.run().unwrap();
    // The harness runs each queued event in its own 0.25 s step, longer than egui's
    // double-click window, so both clicks go into a single frame.
    for pressed in [true, false, true, false] {
        ui.harness().input_mut().events.push(Event::PointerButton {
            pos: knob,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    ui.step();
    ui.run().unwrap();
    let ev = events.borrow().clone();
    assert_eq!(ev, vec![SliderEvent::Reset]);
}

#[test]
fn a_click_on_the_track_jumps_there() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(2)).unwrap();
    let (x, y) = track_x(&ui, "Blue", 0.25).unwrap();
    let at = Pos2::new(x, y);
    ui.harness().hover_at(at);
    press(&mut ui, at, true);
    press(&mut ui, at, false);
    ui.run().unwrap();
    let v = values(&events.borrow());
    assert_eq!(v.len(), 1, "{v:?}");
    assert!((v[0].0 - 0.25).abs() < 0.01, "{v:?}");
}

#[test]
fn arrow_keys_move_the_slider() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    ui.get("Red").unwrap().focus();
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, Key::ArrowRight).unwrap();
    ui.press_key(Modifiers::NONE, Key::ArrowLeft).unwrap();
    ui.press_key(Modifiers::SHIFT, Key::ArrowUp).unwrap();
    ui.press_key(Modifiers::NONE, Key::End).unwrap();
    let v: Vec<f64> = values(&events.borrow()).iter().map(|(v, _)| *v).collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert_eq!(v.len(), 4, "{v:?}");
    assert!(near(v[0], 54.0 / 255.0), "{v:?}");
    assert!(near(v[1], 52.0 / 255.0), "{v:?}");
    assert!(near(v[2], 63.0 / 255.0), "{v:?}");
    assert!(near(v[3], 1.0), "{v:?}");
}

#[test]
fn hue_keys_wrap() {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    let color = ModelColor::new(Model::Hsl, &[0.0, 0.5, 0.5], 1.0).unwrap();
    let mut ui = TestUi::new(tokens, Vec2::new(320.0, 60.0), move |ui| {
        let out = ColorSlider::new(&tokens, color, SliderChannel::Channel(0)).show(ui);
        seen.borrow_mut().extend(out.events);
    })
    .unwrap();
    ui.get("Hue").unwrap().focus();
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, Key::ArrowLeft).unwrap();
    assert_eq!(values(&events.borrow()), vec![(359.0, false)]);
}

#[test]
fn typing_a_value_reports_it() {
    let (mut ui, events) = one_slider(SliderChannel::Alpha).unwrap();
    assert_eq!(
        ui.get("Alpha value").unwrap().value().as_deref(),
        Some("100%")
    );
    let entry = ui.get("Alpha value").unwrap();
    entry.focus();
    ui.run().unwrap();
    ui.press_key(Modifiers::COMMAND, Key::A).unwrap();
    ui.type_text("Alpha value", "40%").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert_eq!(values(&events.borrow()), vec![(0.4, false)]);
}

#[test]
fn slider_channels_and_gradients() {
    assert_eq!(SliderChannel::all(Model::Cmyk).len(), 5);
    let spec = SliderChannel::Channel(2).spec(Model::Oklch).unwrap();
    assert_eq!((spec.letter, spec.name), ("H", "Hue"));
    assert_eq!(spec.display.format(254.63), "254.6°");
    assert_eq!(spec.display.parse(" 120° "), Some(120.0));
    assert!(SliderChannel::Channel(3).spec(Model::Rgb).is_none());
    let red = SliderChannel::Channel(0).spec(Model::Rgb).unwrap();
    assert_eq!(red.display.format(53.0 / 255.0), "53");
    assert_eq!(red.display.parse("x"), None);

    let color = ModelColor::from_color(Model::Rgb, Color::from_rgba8(0, 128, 255, 128));
    let g = SliderChannel::Channel(0).gradient(&color, 3);
    assert_eq!(g[0].to_rgba8(), [0, 128, 255, 255]);
    assert_eq!(g[2].to_rgba8(), [255, 128, 255, 255]);
    let a = SliderChannel::Alpha.gradient(&color, 2);
    assert_eq!(a[0].to_rgba8(), [0, 128, 255, 0]);
    assert_eq!(a[1].to_rgba8(), [0, 128, 255, 255]);
    // The hue gradient ends just before the wrap, not back at red.
    let hsl = ModelColor::new(Model::Hsl, &[0.0, 1.0, 0.5], 1.0).unwrap();
    let h = SliderChannel::Channel(0).gradient(&hsl, 3);
    assert_eq!(h[0].to_rgba8(), [255, 0, 0, 255]);
    assert_eq!(h[1].to_rgba8(), [0, 255, 255, 255]);
    assert_eq!(h[2].to_rgba8(), [255, 0, 0, 255]);
}

/// A strip of three swatches and a grid of two, recording what each reports.
type Seen = Rc<RefCell<(Vec<usize>, Vec<SwatchDrop>, Vec<SwatchDrop>)>>;

fn swatch_ui() -> Result<(TestUi<'static>, Seen), TestError> {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let seen: Seen = Rc::default();
    let s = Rc::clone(&seen);
    let colors = palette();
    let ui = TestUi::new(tokens, Vec2::new(320.0, 200.0), move |ui| {
        let strip: Vec<SwatchItem<'_>> = colors[..3]
            .iter()
            .zip(["Night", "Paper", "Shade Blue"])
            .map(|(&color, name)| SwatchItem {
                color,
                name: Some(name),
            })
            .collect();
        let out = SwatchStrip::new(&tokens, &strip).show(ui);
        let mut s = s.borrow_mut();
        s.0.extend(out.clicked);
        s.1.extend(out.dropped);
        let grid: Vec<SwatchItem<'_>> = colors[3..5]
            .iter()
            .map(|&color| SwatchItem { color, name: None })
            .collect();
        let out = SwatchGrid::new(&tokens, &grid, 4).show(ui);
        s.0.extend(out.clicked.map(|i| i + 100));
        s.2.extend(out.dropped);
    })?;
    Ok((ui, seen))
}

#[test]
fn swatches_are_named_and_clickable() {
    let (mut ui, seen) = swatch_ui().unwrap();
    assert!(ui.has("Night") && ui.has("Shade Blue") && ui.has("#E01B24"));
    ui.click("Shade Blue").unwrap();
    ui.click("#F6D32D").unwrap();
    assert_eq!(seen.borrow().0, vec![2, 101]);
}

fn drag_between(ui: &mut TestUi<'_>, from: Pos2, to: Pos2) -> Result<(), TestError> {
    ui.harness().hover_at(from);
    press(ui, from, true);
    ui.step();
    for k in 1..=6 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 6.0));
        ui.step();
    }
    press(ui, to, false);
    ui.step();
    ui.run()
}

#[test]
fn a_swatch_dropped_on_a_swatch_reports_the_color_and_target() {
    let (mut ui, seen) = swatch_ui().unwrap();
    let from = ui.get("Shade Blue").unwrap().rect().center();
    let to = ui.get("#E01B24").unwrap().rect().center();
    drag_between(&mut ui, from, to).unwrap();
    assert_eq!(
        seen.borrow().2,
        vec![SwatchDrop {
            color: shade_blue(),
            onto: Some(0),
        }]
    );
    assert!(seen.borrow().1.is_empty());
}

#[test]
fn a_swatch_dropped_beside_the_swatches_reports_an_add() {
    let (mut ui, seen) = swatch_ui().unwrap();
    let from = ui.get("Night").unwrap().rect().center();
    // The grid has four columns but two swatches: the third cell is empty space.
    let last = ui.get("#F6D32D").unwrap().rect();
    let to = last.center() + Vec2::new(last.width(), 0.0);
    drag_between(&mut ui, from, to).unwrap();
    assert_eq!(
        seen.borrow().2,
        vec![SwatchDrop {
            color: palette()[0],
            onto: None,
        }]
    );
}

#[test]
fn a_swatch_dropped_on_itself_reports_nothing() {
    let (mut ui, seen) = swatch_ui().unwrap();
    let at = ui.get("Paper").unwrap().rect().center();
    drag_between(&mut ui, at, at + Vec2::new(4.0, 8.0)).unwrap();
    assert!(seen.borrow().1.is_empty());
}

#[test]
fn osd_pill_reports_the_clicked_button() {
    let tokens = Tokens::adwaita(Scheme::Light, ADWAITA_BLUE);
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&clicked);
    let mut ui = TestUi::new(tokens, Vec2::new(240.0, 80.0), move |ui| {
        seen.borrow_mut()
            .extend(OsdPill::new(&tokens, &OSD).show(ui));
    })
    .unwrap();
    ui.click("Zoom In").unwrap();
    ui.click("Fit").unwrap();
    assert_eq!(*clicked.borrow(), vec!["zoom-in", "fit"]);
}

#[test]
fn pills_are_readable_by_assistive_tech() {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let ui = TestUi::new(tokens, Vec2::new(400.0, 100.0), move |ui| {
        let _ = ValuePill::new(&tokens, "rgb(53, 132, 228)").show(ui);
        let _ = HintBar::new(&tokens, &HINTS).show(ui);
    })
    .unwrap();
    assert!(ui.has("rgb(53, 132, 228)"));
    assert!(ui.has("Enter pick, Ctrl+Click multi-pick, Esc cancel"));
}

#[test]
fn tab_commits_a_typed_value() {
    let (mut ui, events) = one_slider(SliderChannel::Alpha).unwrap();
    ui.get("Alpha value").unwrap().focus();
    ui.run().unwrap();
    ui.press_key(Modifiers::COMMAND, Key::A).unwrap();
    ui.type_text("Alpha value", "25").unwrap();
    ui.press_key(Modifiers::NONE, Key::Tab).unwrap();
    assert_eq!(values(&events.borrow()), vec![(0.25, false)]);
}

#[test]
fn a_release_away_from_the_last_move_reports_the_final_value() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let (x0, y) = track_x(&ui, "Red", 0.5).unwrap();
    let (x1, _) = track_x(&ui, "Red", 0.6).unwrap();
    let (x2, _) = track_x(&ui, "Red", 0.8).unwrap();
    ui.harness().hover_at(Pos2::new(x0, y));
    press(&mut ui, Pos2::new(x0, y), true);
    ui.step();
    ui.harness().hover_at(Pos2::new(x1, y));
    ui.step();
    // The last move, the release and a move after it all land in the same frame.
    let end = Pos2::new(x2, y);
    let input = ui.harness().input_mut();
    input.events.push(Event::PointerMoved(end));
    input.events.push(Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    input.events.push(Event::PointerMoved(Pos2::new(x0, y)));
    ui.step();
    ui.run().unwrap();
    let ev = events.borrow().clone();
    assert_eq!(ev.last(), Some(&SliderEvent::DragEnd), "{ev:?}");
    let last = values(&ev).last().unwrap().0;
    assert!((last - 0.8).abs() < 0.01, "{ev:?}");
}

#[test]
fn an_empty_strip_takes_a_drop() {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let seen = Rc::new(RefCell::new((None, Vec::new())));
    let s = Rc::clone(&seen);
    let mut ui = TestUi::new(tokens, Vec2::new(320.0, 200.0), move |ui| {
        let _ = Swatch::new(&tokens, shade_blue())
            .name(Some("Shade Blue"))
            .show(ui);
        let shown = ui.scope(|ui| SwatchStrip::new(&tokens, &[]).show(ui));
        let mut s = s.borrow_mut();
        s.0 = Some(shown.response.rect);
        s.1.extend(shown.inner.dropped);
    })
    .unwrap();
    let strip = seen.borrow().0.unwrap();
    assert!(strip.height() > 0.0, "{strip:?}");
    let from = ui.get("Shade Blue").unwrap().rect().center();
    drag_between(&mut ui, from, strip.center()).unwrap();
    assert_eq!(
        seen.borrow().1,
        vec![SwatchDrop {
            color: shade_blue(),
            onto: None,
        }]
    );
}

#[test]
fn a_focused_swatch_shows_its_name() {
    let (mut ui, _) = swatch_ui().unwrap();
    assert!(!ui.has("Shade Blue\n#3584E4"));
    ui.get("Shade Blue").unwrap().focus();
    ui.run().unwrap();
    assert!(ui.has("Shade Blue\n#3584E4"));
}
