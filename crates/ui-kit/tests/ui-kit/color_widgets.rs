//! Color widgets: the sheet snapshot (sliders for every model, swatches, pills) in dark and
//! light, and what the slider, swatches and OSD pill report when used.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_color::{Model, ModelColor};
use anchan_core::Color;
use anchan_ui_kit::testing::{TestError, TestUi};
use anchan_ui_kit::tokens::label_style;
use anchan_ui_kit::widgets::Icon;
use anchan_ui_kit::widgets::pill::{Hint, HintBar, OsdButton, OsdPill, ValuePill};
use anchan_ui_kit::widgets::slider::{ColorSlider, SliderChannel, SliderEvent};
use anchan_ui_kit::widgets::swatch::{
    Swatch, SwatchDrop, SwatchGrid, SwatchItem, SwatchShape, SwatchStrip,
};
use anchan_ui_kit::{Scheme, Tokens, assert_snapshot};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RichText, Vec2};

use crate::support::{SCHEMES, drag, focus, key, press, tokens};

// The colors below are user content shown by the widgets, not UI colors.
fn anchan_blue() -> Color {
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

/// Sliders for every model (Anchan Blue at 80% alpha), then swatches and pills.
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
            let _ = Swatch::new(t, anchan_blue())
                .name(Some("Anchan Blue"))
                .show(ui);
            let _ = Swatch::new(t, anchan_blue()).selected(true).show(ui);
            let _ = Swatch::new(t, anchan_blue())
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
            .color(Some(anchan_blue()))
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

#[test]
fn color_sheet_matches_baselines() {
    for scheme in SCHEMES {
        let t = tokens(scheme);
        let mut ui = TestUi::new(t, Vec2::new(640.0, 940.0), color_sheet(t)).unwrap();
        for label in ["Red", "Cyan", "Chroma", "Green-red", "Red value"] {
            assert!(ui.has(label), "{label}");
        }
        let image = ui.render().unwrap();
        assert_snapshot!(&format!("color-widgets-{}", scheme.name()), &image);
    }
}

/// The events a slider under test reported.
type Events = Rc<RefCell<Vec<SliderEvent>>>;

/// A UI with one slider for `channel` of `color`, and the events it reports.
fn slider_ui(
    color: ModelColor,
    channel: SliderChannel,
) -> Result<(TestUi<'static>, Events), TestError> {
    let t = tokens(Scheme::Dark);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    let ui = TestUi::new(t, Vec2::new(320.0, 60.0), move |ui| {
        let out = ColorSlider::new(&t, color, channel).show(ui);
        seen.borrow_mut().extend(out.events);
    })?;
    Ok((ui, events))
}

/// [`slider_ui`] for `channel` of Anchan Blue in RGB.
fn one_slider(channel: SliderChannel) -> Result<(TestUi<'static>, Events), TestError> {
    slider_ui(ModelColor::from_color(Model::Rgb, anchan_blue()), channel)
}

/// The track's point for a value in `0..=1`, as the widget lays it out.
fn track_at(ui: &TestUi<'_>, label: &str, f: f32) -> Result<Pos2, TestError> {
    let rect = ui.get(label)?.rect();
    let r = 7.0;
    Ok(Pos2::new(
        rect.left() + r + (rect.width() - 2.0 * r) * f,
        rect.center().y,
    ))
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

/// A [`drag`] with Shift held throughout.
fn shift_drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2) -> Result<(), TestError> {
    ui.harness()
        .event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag(ui, from, to)?;
    ui.harness().event(Event::ModifiersChanged(Modifiers::NONE));
    ui.run()
}

#[test]
fn a_drag_reports_start_values_and_end() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let from = track_at(&ui, "Red", 0.5).unwrap();
    let to = track_at(&ui, "Red", 0.9).unwrap();
    drag(&mut ui, from, to).unwrap();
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
    let from = track_at(&ui, "Green", 0.2).unwrap();
    let to = track_at(&ui, "Green", 0.6).unwrap();
    shift_drag(&mut ui, from, to).unwrap();
    let v = values(&events.borrow());
    assert!(!v.is_empty());
    assert!(v.iter().all(|(_, locked)| *locked), "{v:?}");
}

#[test]
fn double_click_on_the_knob_reports_reset() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let knob = track_at(&ui, "Red", 53.0 / 255.0).unwrap();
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
    let at = track_at(&ui, "Blue", 0.25).unwrap();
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
    focus(&mut ui, "Red").unwrap();
    key(&mut ui, Key::ArrowRight).unwrap();
    key(&mut ui, Key::ArrowLeft).unwrap();
    ui.press_key(Modifiers::SHIFT, Key::ArrowUp).unwrap();
    key(&mut ui, Key::End).unwrap();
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
    let hsl = ModelColor::new(Model::Hsl, &[0.0, 0.5, 0.5], 1.0).unwrap();
    let (mut ui, events) = slider_ui(hsl, SliderChannel::Channel(0)).unwrap();
    focus(&mut ui, "Hue").unwrap();
    key(&mut ui, Key::ArrowLeft).unwrap();
    assert_eq!(values(&events.borrow()), vec![(359.0, false)]);
}

#[test]
fn typing_a_value_reports_it() {
    let (mut ui, events) = one_slider(SliderChannel::Alpha).unwrap();
    assert_eq!(
        ui.get("Alpha value").unwrap().value().as_deref(),
        Some("100%")
    );
    focus(&mut ui, "Alpha value").unwrap();
    ui.press_key(Modifiers::COMMAND, Key::A).unwrap();
    ui.type_text("Alpha value", "40%").unwrap();
    key(&mut ui, Key::Enter).unwrap();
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
    let tokens = tokens(Scheme::Dark);
    let seen: Seen = Rc::default();
    let s = Rc::clone(&seen);
    let colors = palette();
    let ui = TestUi::new(tokens, Vec2::new(320.0, 200.0), move |ui| {
        let strip: Vec<SwatchItem<'_>> = colors[..3]
            .iter()
            .zip(["Night", "Paper", "Anchan Blue"])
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
    assert!(ui.has("Night") && ui.has("Anchan Blue") && ui.has("#E01B24"));
    ui.click("Anchan Blue").unwrap();
    ui.click("#F6D32D").unwrap();
    assert_eq!(seen.borrow().0, vec![2, 101]);
}

#[test]
fn a_swatch_dropped_on_a_swatch_reports_the_color_and_target() {
    let (mut ui, seen) = swatch_ui().unwrap();
    let from = ui.get("Anchan Blue").unwrap().rect().center();
    let to = ui.get("#E01B24").unwrap().rect().center();
    drag(&mut ui, from, to).unwrap();
    assert_eq!(
        seen.borrow().2,
        vec![SwatchDrop {
            color: anchan_blue(),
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
    drag(&mut ui, from, to).unwrap();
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
    drag(&mut ui, at, at + Vec2::new(4.0, 8.0)).unwrap();
    assert!(seen.borrow().1.is_empty());
}

#[test]
fn osd_pill_reports_the_clicked_button() {
    let tokens = tokens(Scheme::Light);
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
    let tokens = tokens(Scheme::Dark);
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
    focus(&mut ui, "Alpha value").unwrap();
    ui.press_key(Modifiers::COMMAND, Key::A).unwrap();
    ui.type_text("Alpha value", "25").unwrap();
    key(&mut ui, Key::Tab).unwrap();
    assert_eq!(values(&events.borrow()), vec![(0.25, false)]);
}

#[test]
fn a_release_away_from_the_last_move_reports_the_final_value() {
    let (mut ui, events) = one_slider(SliderChannel::Channel(0)).unwrap();
    let start = track_at(&ui, "Red", 0.5).unwrap();
    let middle = track_at(&ui, "Red", 0.6).unwrap();
    let end = track_at(&ui, "Red", 0.8).unwrap();
    ui.harness().hover_at(start);
    press(&mut ui, start, true);
    ui.step();
    ui.harness().hover_at(middle);
    ui.step();
    // The last move, the release and a move after it all land in the same frame.
    let input = ui.harness().input_mut();
    input.events.push(Event::PointerMoved(end));
    input.events.push(Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    input.events.push(Event::PointerMoved(start));
    ui.step();
    ui.run().unwrap();
    let ev = events.borrow().clone();
    assert_eq!(ev.last(), Some(&SliderEvent::DragEnd), "{ev:?}");
    let last = values(&ev).last().unwrap().0;
    assert!((last - 0.8).abs() < 0.01, "{ev:?}");
}

#[test]
fn an_empty_strip_takes_a_drop() {
    let tokens = tokens(Scheme::Dark);
    let seen = Rc::new(RefCell::new((None, Vec::new())));
    let s = Rc::clone(&seen);
    let mut ui = TestUi::new(tokens, Vec2::new(320.0, 200.0), move |ui| {
        let _ = Swatch::new(&tokens, anchan_blue())
            .name(Some("Anchan Blue"))
            .show(ui);
        let shown = ui.scope(|ui| SwatchStrip::new(&tokens, &[]).show(ui));
        let mut s = s.borrow_mut();
        s.0 = Some(shown.response.rect);
        s.1.extend(shown.inner.dropped);
    })
    .unwrap();
    let strip = seen.borrow().0.unwrap();
    assert!(strip.height() > 0.0, "{strip:?}");
    let from = ui.get("Anchan Blue").unwrap().rect().center();
    drag(&mut ui, from, strip.center()).unwrap();
    assert_eq!(
        seen.borrow().1,
        vec![SwatchDrop {
            color: anchan_blue(),
            onto: None,
        }]
    );
}

#[test]
fn a_focused_swatch_shows_its_name() {
    let (mut ui, _) = swatch_ui().unwrap();
    assert!(!ui.has("Anchan Blue\n#3584E4"));
    ui.get("Anchan Blue").unwrap().focus();
    ui.run().unwrap();
    assert!(ui.has("Anchan Blue\n#3584E4"));
}

#[test]
fn a_swatch_that_takes_no_drop_reports_none_and_draws_no_ring() {
    let tokens = tokens(Scheme::Dark);
    let dropped: Rc<RefCell<Vec<Color>>> = Rc::default();
    let d = Rc::clone(&dropped);
    let colors = palette();
    let mut ui = TestUi::new(tokens, Vec2::new(200.0, 60.0), move |ui| {
        ui.horizontal(|ui| {
            let _ = Swatch::new(&tokens, colors[0]).name(Some("From")).show(ui);
            let out = Swatch::new(&tokens, colors[2])
                .name(Some("Onto"))
                .no_drop()
                .show(ui);
            d.borrow_mut().extend(out.dropped);
        });
    })
    .unwrap();
    let from = ui.get("From").unwrap().rect().center();
    let onto = ui.get("Onto").unwrap().rect();
    let before = ui.render().unwrap();
    // Held over the target: no ring, so it looks as it did.
    ui.harness().hover_at(from);
    ui.harness().event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    ui.step();
    ui.harness().hover_at(onto.center());
    ui.step();
    ui.step();
    let during = ui.render().unwrap();
    let ring = |p: &tiny_skia::Pixmap| {
        let x = (onto.min.x + 1.0) as u32;
        let y = onto.center().y as u32;
        p.pixel(x, y).map(|c| (c.red(), c.green(), c.blue()))
    };
    assert_eq!(ring(&before), ring(&during), "no drop ring");
    ui.harness().event(Event::PointerButton {
        pos: onto.center(),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    ui.step();
    assert!(dropped.borrow().is_empty());
}
