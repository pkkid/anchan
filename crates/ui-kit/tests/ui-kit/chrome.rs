//! Chrome widgets: the gallery snapshot in dark and light, the metrics of docs/ux-guidelines.md
//! §4 and §5 measured on the rendered widgets, and keyboard and pointer behaviour.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use anchan_ui_kit::testing::{TestError, TestUi};
use anchan_ui_kit::widgets::{
    AlertDialog, Appearance, Button, ButtonLayout, Card, Dropdown, Entry, HeaderBar, Icon, Row,
    Segmented, Switch, Toast, ToastEvent, Toasts, WindowButton, button, card, dialog, entry,
    headerbar, menu, popover, segmented, switch, toast,
};
use anchan_ui_kit::{Scheme, Tokens, assert_snapshot};
use egui::epaint::{RectShape, Shape};
use egui::{Color32, CornerRadius, Key, Popup, Rect, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};

use crate::support::{SCHEMES, advance, focus, key, tokens};

/// The icon buttons of the gallery: (accessible name, tooltip).
const ICON_BUTTONS: [(&str, &str); 4] = [
    ("Copy", "Copy  Ctrl+C"),
    ("Main menu", "Main menu  F10"),
    ("Add color", "Add color"),
    ("Close", "Close"),
];

/// Everything the gallery reports back to the test.
#[derive(Default)]
struct Seen {
    tool: usize,
    tab: usize,
    model: usize,
    copy_on_pick: bool,
    hex: String,
    fired: Vec<String>,
    header: Option<Rect>,
    window: Option<WindowButton>,
    toast: Option<ToastEvent>,
}

/// The gallery page: a header bar, every button kind, the segmented control, an entry and a
/// dropdown, a card of rows, a popover menu and a toast. `open_menu` opens the main menu on
/// the first frame so the snapshot shows it.
fn gallery(tokens: Tokens, seen: Rc<RefCell<Seen>>, open_menu: bool) -> impl FnMut(&mut egui::Ui) {
    let first = Cell::new(open_menu);
    let mut toasts = Toasts::new();
    toasts.push(Toast::new(1, "Added to Anchan Brand").with_undo());
    move |ui| {
        let t = &tokens;
        let mut s = seen.borrow_mut();
        let s = &mut *s;
        ui.spacing_mut().item_spacing = Vec2::splat(t.spacing.grid * 3.0);
        let out = HeaderBar::new(t, "Anchan Blue")
            .subtitle("Anchan Brand palette")
            .button_layout(ButtonLayout::parse("appmenu:close"))
            .show(
                ui,
                |ui| {
                    let _ = ui.add(Segmented::new(
                        t,
                        "tool",
                        &mut s.tool,
                        &["Snap", "Pick", "Ruler"],
                    ));
                    let _ = ui.add(Button::new(t, "Pick color").accent());
                },
                |ui| {
                    let menu_button =
                        ui.add(Button::icon(t, Icon::Menu, "Main menu").shortcut("F10"));
                    if first.replace(false) {
                        Popup::open_id(ui.ctx(), menu::popover_id(&menu_button));
                    }
                    let fired = popover(t, &menu_button, |m| {
                        m.section("Copy as");
                        let mut fired = None;
                        if m.radio("#3584E4", true, Some("Ctrl+1")).clicked() {
                            fired = Some("hex");
                        }
                        if m.radio("rgb(53, 132, 228)", false, Some("Ctrl+2"))
                            .clicked()
                        {
                            fired = Some("rgb");
                        }
                        m.check("Show cursor readout", &mut s.copy_on_pick, None);
                        let _ = m.submenu("Background", |m| {
                            let _ = m.radio("Dark", true, None);
                            let _ = m.radio("Light", false, None);
                        });
                        m.separator();
                        if m.item("Keyboard shortcuts", Some("Ctrl+?")).clicked() {
                            fired = Some("shortcuts");
                        }
                        if m.item("Edit formats…", None).clicked() {
                            fired = Some("formats");
                        }
                        fired
                    })
                    .flatten();
                    if let Some(f) = fired {
                        s.fired.push(f.to_string());
                    }
                    let _ = ui.add(Button::icon(t, Icon::Copy, "Copy").shortcut("Ctrl+C"));
                },
            );
        s.header = Some(out.rect);
        if out.window.is_some() {
            s.window = out.window;
        }

        egui::Frame::new()
            .inner_margin(t.spacing.panel as i8)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(t.spacing.grid * 3.0);
                ui.horizontal(|ui| {
                    let _ = ui.add(Button::new(t, "Flat").flat());
                    let _ = ui.add(Button::new(t, "Raised"));
                    let _ = ui.add(Button::new(t, "Accent").accent());
                    let _ = ui.add(Button::new(t, "Delete").destructive());
                    let _ = ui.add(Button::new(t, "New palette").with_icon(Icon::Plus));
                    let _ = ui.add(Button::icon(t, Icon::Plus, "Add color"));
                    let _ = ui.add_enabled(false, Button::new(t, "Disabled"));
                });
                let _ = ui.add(
                    Segmented::new(t, "tab", &mut s.tab, &["Adjust", "Formats", "Mix"]).expand(),
                );
                ui.horizontal(|ui| {
                    let _ = ui.add(
                        Entry::new(t, &mut s.hex, "Hex value")
                            .monospace()
                            .width(220.0),
                    );
                    let _ = ui.add(Dropdown::new(
                        t,
                        "Color model",
                        &mut s.model,
                        &["RGB", "HSL", "OKLCH"],
                    ));
                    let mut on = true;
                    let _ = ui.add(Switch::new(t, &mut on, "Demo switch"));
                });
                Card::new(t).show(ui, |card| {
                    let _ = card.row(Row::new("Copy on pick").switch(&mut s.copy_on_pick));
                    let _ = card.row(Row::new("Palette").value("Anchan Brand"));
                    let _ = card.row(
                        Row::new("Color formats")
                            .subtitle("Hex, RGB, HSL")
                            .chevron(),
                    );
                    let _ = card.row(Row::new("Export palette").button("Export"));
                });
            });
        if let Some(e) = toasts.show(t, ui) {
            s.toast = Some(e);
        }
    }
}

fn open(
    scheme: Scheme,
    open_menu: bool,
) -> Result<(TestUi<'static>, Rc<RefCell<Seen>>), TestError> {
    let seen = Rc::new(RefCell::new(Seen {
        hex: "#3584E4".into(),
        ..Seen::default()
    }));
    let t = tokens(scheme);
    let ui = TestUi::new(
        t,
        Vec2::new(720.0, 600.0),
        gallery(t, Rc::clone(&seen), open_menu),
    )?;
    Ok((ui, seen))
}

#[test]
fn gallery_matches_baselines() {
    for scheme in SCHEMES {
        let (mut ui, _) = open(scheme, true).unwrap();
        assert!(ui.has("Edit formats…"), "the menu is open in the snapshot");
        let image = ui.render().unwrap();
        assert_snapshot!(&format!("chrome-{}", scheme.name()), &image);
    }
}

// Metrics: docs/ux-guidelines.md §4 (radii, spacing) and §5 (components).

#[test]
fn metrics_follow_the_guidelines() {
    let t = tokens(Scheme::Dark);
    let b = button::metrics(&t);
    assert_eq!((b.height, b.radius, b.padding_x), (34.0, 8, 12.0));
    let e = entry::metrics(&t);
    assert_eq!((e.height, e.radius), (34.0, 8));
    let s = segmented::metrics(&t);
    assert_eq!((s.height, s.radius), (34.0, 7));
    assert_eq!(s.track_radius(), 10);
    let c = card::metrics(&t);
    assert_eq!(
        (c.radius, c.row, c.row_subtitle, c.padding_x),
        (12, 46.0, 56.0, 12.0)
    );
    let m = menu::metrics(&t);
    assert_eq!((m.item, m.radius), (32.0, 12));
    let h = headerbar::metrics(&t);
    assert_eq!(h.height, 48.0);
    let d = dialog::metrics(&t);
    assert_eq!(d.radius, 14);
    let w = switch::metrics(&t);
    assert_eq!((w.width, w.height, w.knob), (46.0, 26.0, 20.0));
    // Controls are 32 to 36 px tall, on the 4 px grid where the guidelines give one size.
    for control in [b.height, e.height, s.height] {
        assert!((32.0..=36.0).contains(&control), "{control}");
    }
    for step in [b.padding_x, c.padding_x, c.row - 2.0, h.height, m.item] {
        assert_eq!(step % t.spacing.grid, 0.0, "{step} is off the 4 px grid");
    }
}

fn size(ui: &TestUi<'_>, label: &str) -> Vec2 {
    ui.get(label).map_or(Vec2::ZERO, |n| n.rect().size())
}

/// Every filled rectangle drawn in the last frame.
fn rects(ui: &mut TestUi<'_>) -> Vec<RectShape> {
    fn walk(shape: &Shape, out: &mut Vec<RectShape>) {
        match shape {
            Shape::Rect(r) => out.push(r.clone()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &ui.harness().output().shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// The radius of the filled rectangle drawn exactly over `rect`.
fn radius_at(ui: &mut TestUi<'_>, rect: Rect) -> Option<CornerRadius> {
    rects(ui)
        .into_iter()
        .find(|r| r.rect == rect && r.fill != Color32::TRANSPARENT)
        .map(|r| r.corner_radius)
}

#[test]
fn rendered_widgets_have_the_documented_sizes_and_radii() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    assert_eq!(seen.borrow().header.map(|r| r.height()), Some(48.0));
    assert_eq!(size(&ui, "Raised").y, 34.0);
    assert_eq!(size(&ui, "Main menu"), Vec2::splat(34.0));
    assert_eq!(size(&ui, "Hex value").y, 34.0);
    assert_eq!(size(&ui, "Color model").y, 34.0);
    assert_eq!(size(&ui, "Demo switch"), Vec2::new(46.0, 26.0));
    // Segments sit 3 px inside the 34 px track.
    assert_eq!(size(&ui, "Formats").y, 28.0);
    // Card rows: 46 px, 56 with a subtitle.
    assert_eq!(size(&ui, "Palette").y, 46.0);
    assert_eq!(size(&ui, "Color formats").y, 56.0);

    let raised = ui.get("Raised").unwrap().rect();
    assert_eq!(radius_at(&mut ui, raised), Some(CornerRadius::same(8)));
    let active_tab = ui.get("Adjust").unwrap().rect();
    assert_eq!(radius_at(&mut ui, active_tab), Some(CornerRadius::same(7)));
    // The card is the union of its rows, rounded 12.
    let first = ui.get("Copy on pick").unwrap().rect();
    let card_rect = rects(&mut ui).into_iter().find(|r| {
        r.rect.contains_rect(first.expand(1.0)) && r.corner_radius == CornerRadius::same(12)
    });
    assert!(card_rect.is_some(), "the card is rounded 12");
}

#[test]
fn menu_items_are_32_px_and_the_popover_is_rounded_12() {
    let (mut ui, _) = open(Scheme::Dark, false).unwrap();
    assert!(!ui.has("Edit formats…"));
    ui.click("Main menu").unwrap();
    assert_eq!(size(&ui, "Edit formats…").y, 32.0);
    assert_eq!(size(&ui, "Show cursor readout").y, 32.0);
    let popover_bg = tokens(Scheme::Dark).colors.popover_bg;
    let item = ui.get("Edit formats…").unwrap().rect();
    let frame = rects(&mut ui)
        .into_iter()
        .find(|r| r.fill == popover_bg && r.rect.contains_rect(item));
    assert_eq!(frame.map(|r| r.corner_radius), Some(CornerRadius::same(12)));
}

// Behaviour.

#[test]
fn segmented_control_switches_by_click_and_arrow_keys() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    ui.click("Formats").unwrap();
    assert_eq!(seen.borrow().tab, 1);
    focus(&mut ui, "Formats").unwrap();
    key(&mut ui, Key::ArrowRight).unwrap();
    assert_eq!(seen.borrow().tab, 2);
    assert!(
        ui.get("Mix").unwrap().is_focused(),
        "focus follows the choice"
    );
    key(&mut ui, Key::ArrowRight).unwrap();
    assert_eq!(seen.borrow().tab, 2, "the last segment stays chosen");
    key(&mut ui, Key::ArrowLeft).unwrap();
    key(&mut ui, Key::ArrowLeft).unwrap();
    assert_eq!(seen.borrow().tab, 0);
    key(&mut ui, Key::End).unwrap();
    assert_eq!(seen.borrow().tab, 2);
    // The header switcher is a separate control.
    assert_eq!(seen.borrow().tool, 0);
    ui.click("Ruler").unwrap();
    assert_eq!(seen.borrow().tool, 2);
}

#[test]
fn icon_segments_are_narrow_and_keep_their_labels_as_names() {
    let t = tokens(Scheme::Dark);
    let tab = Rc::new(Cell::new(0));
    let shared = Rc::clone(&tab);
    let mut ui = TestUi::new(t, Vec2::new(240.0, 60.0), move |ui| {
        let mut chosen = shared.get();
        let icons = [Icon::Adjust, Icon::Palettes];
        let tabs = Segmented::new(&t, "tabs", &mut chosen, &["Adjust", "Palettes"]);
        let _ = ui.add(tabs.icons(&icons));
        let _ = ui.add(Segmented::new(&t, "text", &mut 0, &["Color", "Swatches"]));
        shared.set(chosen);
    })
    .unwrap();
    ui.run().unwrap();
    ui.click("Palettes").unwrap();
    assert_eq!(tab.get(), 1);
    let width = |label: &str| ui.get(label).unwrap().rect().width();
    assert!(
        width("Palettes") < width("Swatches"),
        "an icon segment is narrower than a text one"
    );
}

#[test]
fn menu_items_fire_by_click_and_enter() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    ui.click("Main menu").unwrap();
    ui.click("Edit formats…").unwrap();
    assert_eq!(seen.borrow().fired, ["formats"]);
    assert!(!ui.has("Edit formats…"), "a fired item closes the menu");

    ui.click("Main menu").unwrap();
    focus(&mut ui, "Keyboard shortcuts").unwrap();
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(seen.borrow().fired, ["formats", "shortcuts"]);
    assert!(!ui.has("Keyboard shortcuts"));

    // A check item flips its value and reports its state.
    ui.click("Main menu").unwrap();
    ui.click("Show cursor readout").unwrap();
    assert!(seen.borrow().copy_on_pick);
}

#[test]
fn submenus_open_from_their_item() {
    let (mut ui, _) = open(Scheme::Dark, false).unwrap();
    ui.click("Main menu").unwrap();
    assert!(!ui.has("Light"));
    ui.get("Background").unwrap().hover();
    ui.run().unwrap();
    assert!(ui.has("Light"));
}

#[test]
fn esc_closes_popovers() {
    let (mut ui, _) = open(Scheme::Dark, false).unwrap();
    ui.click("Main menu").unwrap();
    assert!(ui.has("Edit formats…"));
    key(&mut ui, Key::Escape).unwrap();
    assert!(!ui.has("Edit formats…"));

    ui.click("Color model").unwrap();
    assert!(ui.has("OKLCH"));
    key(&mut ui, Key::Escape).unwrap();
    assert!(!ui.has("OKLCH"));
}

#[test]
fn dropdown_picks_an_option() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    assert_eq!(
        ui.get("Color model").unwrap().value().as_deref(),
        Some("RGB")
    );
    ui.click("Color model").unwrap();
    ui.click("HSL").unwrap();
    assert_eq!(seen.borrow().model, 1);
    assert!(!ui.has("OKLCH"));
    assert_eq!(
        ui.get("Color model").unwrap().value().as_deref(),
        Some("HSL")
    );
}

#[test]
fn every_icon_button_has_a_tooltip_and_an_accessible_name() {
    let (mut ui, _) = open(Scheme::Dark, false).unwrap();
    for (name, tooltip) in ICON_BUTTONS {
        let node = ui.get(name).unwrap();
        assert_eq!(node.accesskit_node().role(), egui::Role::Button, "{name}");
        node.hover();
        ui.run().unwrap();
        // The tooltip shows after the hover delay.
        advance(&mut ui, 10.0).unwrap();
        let shown = ui
            .harness()
            .query_all_by_label(tooltip)
            .any(|n| n.accesskit_node().role() == egui::Role::Label);
        assert!(shown, "{name} shows the tooltip {tooltip:?}");
    }
    // No icon button is built without a name: the constructor takes one.
    let t = tokens(Scheme::Dark);
    for icon in Icon::ALL {
        assert_eq!(
            Button::icon(&t, icon, "Name").tooltip().as_deref(),
            Some("Name")
        );
    }
    assert_eq!(Button::new(&t, "Copy").tooltip(), None);
    assert_eq!(
        Button::new(&t, "Copy")
            .shortcut("Ctrl+C")
            .tooltip()
            .as_deref(),
        Some("Copy  Ctrl+C")
    );
}

#[test]
fn header_bar_follows_the_button_layout() {
    assert_eq!(ButtonLayout::gnome_default().end, [WindowButton::Close]);
    let l = ButtonLayout::parse("close,minimize:appmenu");
    assert_eq!(l.start, [WindowButton::Close, WindowButton::Minimize]);
    assert!(l.end.is_empty());
    let l = ButtonLayout::parse("appmenu:minimize,maximize,close");
    assert!(l.start.is_empty());
    assert_eq!(
        l.end,
        [
            WindowButton::Minimize,
            WindowButton::Maximize,
            WindowButton::Close
        ]
    );
    assert_eq!(ButtonLayout::parse("icon,spacer").end, []);

    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    assert!(ui.has("Anchan Blue"));
    let close = ui.get("Close").unwrap().rect();
    let menu = ui.get("Main menu").unwrap().rect();
    assert!(
        close.min.x > menu.max.x,
        "close is the last item at the end"
    );
    ui.click("Close").unwrap();
    assert_eq!(seen.borrow().window, Some(WindowButton::Close));
}

#[test]
fn card_rows_report_their_controls() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    assert_eq!(
        ui.get("Palette").unwrap().value().as_deref(),
        Some("Anchan Brand")
    );
    ui.click("Copy on pick").unwrap();
    assert!(seen.borrow().copy_on_pick);
    assert_eq!(
        ui.get("Copy on pick").unwrap().accesskit_node().role(),
        egui::Role::Switch
    );
    ui.type_text("Hex value", "AB").unwrap();
    assert_eq!(seen.borrow().hex, "#3584E4AB");
}

#[test]
fn toast_undo_reports_and_dismisses() {
    let (mut ui, seen) = open(Scheme::Dark, false).unwrap();
    assert!(ui.has("Added to Anchan Brand"));
    ui.click("Undo").unwrap();
    assert_eq!(seen.borrow().toast, Some(ToastEvent::Undo(1)));
    assert!(!ui.has("Added to Anchan Brand"));
}

#[test]
fn toasts_time_out_and_queue() {
    let t = tokens(Scheme::Dark);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    let mut toasts = Toasts::new();
    toasts.push(Toast::new(1, "Copied").seconds(2.0));
    toasts.push(Toast::new(2, "Saved to Pictures/Screenshots"));
    toasts.push(Toast::new(1, "Copied #3584E4").seconds(2.0));
    let mut ui = TestUi::new(t, Vec2::new(400.0, 200.0), move |ui| {
        if let Some(e) = toasts.show(&t, ui) {
            seen.borrow_mut().push(e);
        }
    })
    .unwrap();
    assert!(
        ui.has("Copied #3584E4"),
        "a toast with the same id replaces the queued one"
    );
    assert!(
        !ui.has("Saved to Pictures/Screenshots"),
        "one toast at a time"
    );
    advance(&mut ui, 3.0).unwrap();
    assert_eq!(*events.borrow(), [ToastEvent::Dismissed(1)]);
    assert!(ui.has("Saved to Pictures/Screenshots"));
    ui.click("Dismiss").unwrap();
    assert_eq!(
        *events.borrow(),
        [ToastEvent::Dismissed(1), ToastEvent::Dismissed(2)]
    );
}

/// The events a toast under test reported.
type Events = Rc<RefCell<Vec<ToastEvent>>>;

/// A "Copied" confirmation with a check, alone in a small window, and its events.
fn confirmation_ui(scheme: Scheme) -> Result<(TestUi<'static>, Events), TestError> {
    let t = tokens(scheme);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    let mut toasts = Toasts::new();
    toasts.push(Toast::new(1, "Copied").with_icon(Icon::Check));
    let ui = TestUi::new(t, Vec2::new(240.0, 90.0), move |ui| {
        if let Some(e) = toasts.show(&t, ui) {
            seen.borrow_mut().push(e);
        }
    })?;
    Ok((ui, events))
}

/// How far `image` is from `other`: the largest difference of any channel.
fn largest_difference(image: &tiny_skia::Pixmap, other: &tiny_skia::Pixmap) -> u8 {
    image
        .data()
        .iter()
        .zip(other.data())
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

#[test]
fn a_confirmation_shows_a_check_then_fades_out_smoothly() {
    for scheme in SCHEMES {
        let (mut ui, _) = confirmation_ui(scheme).unwrap();
        assert!(ui.has("Copied"));
        let image = ui.render().unwrap();
        assert_snapshot!(&format!("toast-{}", scheme.name()), &image);
    }

    let (mut ui, events) = confirmation_ui(Scheme::Dark).unwrap();
    let start = ui.harness().input().time.unwrap_or(0.0);
    let full = ui.render().unwrap();
    let at = |ui: &mut TestUi<'_>, t: f64| {
        ui.harness().input_mut().time = Some(start + t);
        ui.step();
        ui.render().unwrap()
    };
    // Readable: unchanged until the fade starts, well after a glance.
    let held = at(&mut ui, toast::DEFAULT_SECONDS - toast::FADE_SECONDS - 0.05);
    assert!(largest_difference(&held, &full) <= 2, "still fully shown");
    // Fading: part way between the toast and nothing.
    let half = at(&mut ui, toast::DEFAULT_SECONDS - toast::FADE_SECONDS / 2.0);
    assert!(largest_difference(&half, &full) > 8, "fading");
    assert!(events.borrow().is_empty(), "not gone yet");
    // Gone at the end.
    at(&mut ui, toast::DEFAULT_SECONDS + 0.5);
    ui.step();
    assert_eq!(*events.borrow(), [ToastEvent::Dismissed(1)]);
    assert!(!ui.has("Copied"));

    // The fade eases: full, then gently down to nothing.
    assert_eq!(toast::fade(5.0), 1.0);
    assert_eq!(toast::fade(toast::FADE_SECONDS), 1.0);
    assert!((toast::fade(toast::FADE_SECONDS / 2.0) - 0.5).abs() < 1e-6);
    assert_eq!(toast::fade(0.0), 0.0);
    assert_eq!(toast::fade(-1.0), 0.0);
}

/// A "Discard changes?" dialog that asks for the destructive response as its default.
fn discard_dialog() -> AlertDialog {
    AlertDialog::new("discard-test", "Discard changes?")
        .body("The capture has unsaved annotations.")
        .response("cancel", "Cancel", Appearance::Default)
        .response("save", "Save", Appearance::Suggested)
        .response("discard", "Discard", Appearance::Destructive)
        .default_response("discard")
        .close_response("discard")
}

/// The responses a dialog under test picked.
type Chosen = Rc<RefCell<Vec<String>>>;

fn dialog_ui(scheme: Scheme) -> Result<(TestUi<'static>, Chosen), TestError> {
    let t = tokens(scheme);
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&chosen);
    let dialog = discard_dialog();
    let ui = TestUi::new(t, Vec2::new(480.0, 320.0), move |ui| {
        let _ = ui.add(Button::new(&t, "Behind"));
        if seen.borrow().is_empty()
            && let Some(id) = dialog.show(&t, ui.ctx())
        {
            seen.borrow_mut().push(id);
        }
    })?;
    Ok((ui, chosen))
}

#[test]
fn dialog_default_is_the_safe_response() {
    let d = discard_dialog();
    assert_eq!(
        d.default_id(),
        Some("cancel"),
        "a destructive default is refused"
    );
    assert_eq!(
        d.close_id(),
        Some("cancel"),
        "a destructive close response is refused"
    );
    let d = discard_dialog().default_response("save");
    assert_eq!(d.default_id(), Some("save"));

    let (mut ui, chosen) = dialog_ui(Scheme::Dark).unwrap();
    assert!(ui.has("Discard changes?"));
    assert!(
        ui.get("Cancel").unwrap().is_focused(),
        "the safe default has focus"
    );
    key(&mut ui, Key::Enter).unwrap();
    assert_eq!(*chosen.borrow(), ["cancel"]);
    assert!(!ui.has("Discard changes?"));
}

#[test]
fn esc_closes_the_dialog_with_the_safe_response() {
    let (mut ui, chosen) = dialog_ui(Scheme::Light).unwrap();
    key(&mut ui, Key::Escape).unwrap();
    assert_eq!(*chosen.borrow(), ["cancel"]);
}

#[test]
fn dialog_responses_fire_by_click_and_block_the_window() {
    let (mut ui, chosen) = dialog_ui(Scheme::Dark).unwrap();
    ui.click("Behind").unwrap();
    assert!(chosen.borrow().is_empty(), "the window behind is blocked");
    ui.click("Discard").unwrap();
    assert_eq!(*chosen.borrow(), ["discard"]);
    let image = ui.render().unwrap();
    assert_eq!(image.width(), 480);
}

#[test]
fn a_reopened_dialog_focuses_the_safe_default_again() {
    let t = tokens(Scheme::Dark);
    let open = Rc::new(Cell::new(true));
    let shown = Rc::clone(&open);
    let dialog = discard_dialog();
    let mut ui = TestUi::new(t, Vec2::new(480.0, 320.0), move |ui| {
        let _ = ui.add(Button::new(&t, "Behind"));
        if shown.get() {
            let _ = dialog.show(&t, ui.ctx());
        }
    })
    .unwrap();
    assert!(ui.get("Cancel").unwrap().is_focused());
    // The caller closes it without a response; its buttons and their focus go away.
    open.set(false);
    ui.run().unwrap();
    assert!(!ui.has("Cancel"));
    open.set(true);
    ui.run().unwrap();
    assert!(
        ui.get("Cancel").unwrap().is_focused(),
        "reopening focuses the default"
    );
}

#[test]
fn every_row_exposes_its_title_and_subtitle() {
    let t = tokens(Scheme::Dark);
    let ui = TestUi::new(t, Vec2::new(400.0, 300.0), move |ui| {
        let mut on = false;
        Card::new(&t).show(ui, |card| {
            let _ = card.row(Row::new("Plain").subtitle("Just text"));
            let _ = card.row(Row::new("Export palette").button("Export"));
            let _ = card.row(
                Row::new("Live preview")
                    .subtitle("Updates as you drag")
                    .switch(&mut on),
            );
            let _ = card.row(
                Row::new("Color formats")
                    .subtitle("Hex, RGB, HSL")
                    .chevron(),
            );
        });
    })
    .unwrap();
    let description = |ui: &TestUi<'_>, label: &str| {
        ui.get(label)
            .ok()
            .and_then(|n| n.accesskit_node().description())
    };
    assert_eq!(description(&ui, "Plain").as_deref(), Some("Just text"));
    assert!(ui.has("Export palette") && ui.has("Export"));
    assert_eq!(
        ui.get("Live preview").unwrap().accesskit_node().role(),
        egui::Role::Switch
    );
    assert_eq!(
        description(&ui, "Live preview").as_deref(),
        Some("Updates as you drag")
    );
    assert_eq!(
        description(&ui, "Color formats").as_deref(),
        Some("Hex, RGB, HSL")
    );
}

#[test]
fn submenus_share_the_popover_frame() {
    let (mut ui, _) = open(Scheme::Dark, false).unwrap();
    ui.click("Main menu").unwrap();
    ui.get("Background").unwrap().hover();
    ui.run().unwrap();
    let item = ui.get("Light").unwrap().rect();
    assert_eq!(item.height(), 32.0);
    let t = tokens(Scheme::Dark);
    let frame = rects(&mut ui)
        .into_iter()
        .find(|r| r.fill == t.colors.popover_bg && r.rect.contains_rect(item));
    let frame = frame.unwrap();
    assert_eq!(frame.corner_radius, CornerRadius::same(12));
    assert_eq!(frame.stroke.width, 0.0, "no outline, like the root popover");
    assert_eq!(item.min.x - frame.rect.min.x, menu::metrics(&t).padding);
}

// Icons: the Material Symbols subset (docs/development.md, "Adding an icon").

/// Every icon as a named icon button, in rows of eleven.
fn icon_gallery(t: Tokens) -> impl FnMut(&mut egui::Ui) {
    move |ui| {
        for row in Icon::ALL.chunks(11) {
            ui.horizontal(|ui| {
                for icon in row {
                    let _ = ui.add(Button::icon(&t, *icon, format!("{icon:?}")));
                }
            });
        }
    }
}

#[test]
fn icons_match_baselines() {
    for scheme in SCHEMES {
        let t = tokens(scheme);
        let mut ui = TestUi::new(t, Vec2::new(480.0, 172.0), icon_gallery(t)).unwrap();
        for icon in Icon::ALL {
            assert!(
                ui.has(&format!("{icon:?}")),
                "{icon:?} is found by its name"
            );
        }
        let image = ui.render().unwrap();
        assert_snapshot!(&format!("icons-{}", scheme.name()), &image);
    }
}

#[test]
fn every_font_icon_is_in_the_subset() {
    let ctx = egui::Context::default();
    anchan_ui_kit::apply(&ctx, &tokens(Scheme::Dark));
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let font = egui::FontId::new(
        button::ICON_SIZE,
        egui::FontFamily::Name(anchan_ui_kit::fonts::ICONS.into()),
    );
    let symbols: Vec<char> = Icon::ALL.iter().filter_map(|i| i.symbol()).collect();
    for c in &symbols {
        assert!(
            ctx.fonts_mut(|f| f.has_glyph(&font, *c)),
            "U+{:04X} is missing from the icon font: rerun scripts/icon-subset.py",
            *c as u32
        );
    }
    // icons.txt names exactly the glyphs the enum uses, so the subset holds nothing extra.
    let names = include_str!("../../assets/icons/icons.txt")
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .count();
    assert_eq!(names, symbols.len(), "icons.txt and Icon::symbol disagree");
    let mut unique = symbols.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), symbols.len(), "two icons share a code point");
    assert!(anchan_ui_kit::fonts::MATERIAL_SYMBOLS.len() < 100 * 1024);
}
