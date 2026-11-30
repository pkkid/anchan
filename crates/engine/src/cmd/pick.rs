//! The `pick` area: the headless Pick commands (docs/commands.md, pick).
//!
//! The current color lives in [`crate::pick::PickState`] on the session. Edits (`pick.set`,
//! `pick.adjust`, `pick.alpha.set`, `pick.revert`) record a [`PickChange`] on the Pick undo
//! stack and return the new state. The queries read the state or a color given in the params
//! and change nothing. `pick.sample`, `pick.copy` and `pick.paste` reach the desktop through
//! the platform; the loupe commands are in `cmd/loupe.rs` and share [`finish_picks`].

use std::path::Path;
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_color::{Format, Harmony, Model, ModelColor, format, parse, tints};
use shade_core::{Color, Error, ErrorCode};
use shade_platform::{ClipboardData, RgbaImage};

use crate::history;
use crate::loupe::MAX_PICKS;
use crate::palettes;
use crate::pick::{PickChange, color_json, model_id};
use crate::session::Session;
use crate::view::{Tool, WindowRequest};
use crate::spec::{
    CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, NoParams, ParamsSpec,
    always, parse as parse_params,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "pick.sample",
        label: "Pick color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SampleParams>(),
        effect: Effect::System,
        history: History::Pick,
        needs: Needs::Display,
        enabled: always,
        run: sample,
    },
    CommandSpec {
        id: "pick.get",
        label: "Current color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: get,
    },
    CommandSpec {
        id: "pick.sample_image",
        label: "Sample image",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SampleImageParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: sample_image,
    },
    CommandSpec {
        id: "pick.set",
        label: "Set color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SetParams>(),
        effect: Effect::Write,
        history: History::Pick,
        needs: Needs::Headless,
        enabled: always,
        run: set,
    },
    CommandSpec {
        id: "pick.adjust",
        label: "Adjust channel",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<AdjustParams>(),
        effect: Effect::Write,
        history: History::Pick,
        needs: Needs::Headless,
        enabled: always,
        run: adjust,
    },
    CommandSpec {
        id: "pick.alpha.set",
        label: "Set opacity",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<AlphaParams>(),
        effect: Effect::Write,
        history: History::Pick,
        needs: Needs::Headless,
        enabled: always,
        run: alpha_set,
    },
    CommandSpec {
        id: "pick.revert",
        label: "Revert to previous",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::Pick,
        needs: Needs::Headless,
        enabled: can_revert,
        run: revert,
    },
    CommandSpec {
        id: "pick.parse",
        label: "Parse color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ParseParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: parse_color,
    },
    CommandSpec {
        id: "pick.format",
        label: "Format color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<FormatParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: format_color,
    },
    CommandSpec {
        id: "pick.format.list",
        label: "List formats",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: format_list,
    },
    CommandSpec {
        id: "pick.copy",
        label: "Copy color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CopyParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: can_copy,
        run: copy,
    },
    CommandSpec {
        id: "pick.paste",
        label: "Paste color",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::Pick,
        needs: Needs::Display,
        enabled: always,
        run: paste,
    },
    CommandSpec {
        id: "pick.tints",
        label: "Tints and shades",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<TintsParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: tints_cmd,
    },
    CommandSpec {
        id: "pick.harmony",
        label: "Harmonies",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<HarmonyParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: harmony,
    },
    CommandSpec {
        id: "pick.undo",
        label: "Undo",
        menu: "",
        keys: &[(Context::Pick, "Ctrl+Z")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_undo,
        run: undo,
    },
    CommandSpec {
        id: "pick.redo",
        label: "Redo",
        menu: "",
        keys: &[(Context::Pick, "Ctrl+Shift+Z")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_redo,
        run: redo,
    },
];

const TARGET: History = History::Pick;

/// The sampling square sizes `pick.sample_image` accepts.
const SAMPLE_SIZES: [u32; 3] = [1, 3, 5];

/// `pick.sample`: the platform eyedropper.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SampleParams {
    /// Keep picking until the user cancels, adding each color to the active palette.
    #[serde(default)]
    multi: bool,
}

/// `pick.copy`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyParams {
    /// The format id to copy in.
    #[serde(default)]
    format: Option<Format>,
    /// A starred format slot instead, 1 to 3 (`pick.starred_formats`).
    #[serde(default, deserialize_with = "starred_slot")]
    #[schemars(range(min = 1, max = 3))]
    starred: Option<u8>,
}

/// A starred slot must be 1, 2 or 3, so a bad slot is `bad_params`, not `disabled`.
fn starred_slot<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    let slot = Option::<u8>::deserialize(d)?;
    match slot {
        Some(1..=3) | None => Ok(slot),
        Some(n) => Err(serde::de::Error::custom(format!(
            "starred must be 1, 2 or 3, got {n}"
        ))),
    }
}

/// `pick.sample_image`: the pixel at `(x, y)` of a PNG, or the average of the `size` x `size`
/// square centred on it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SampleImageParams {
    /// The PNG file to read.
    path: String,
    /// Column of the centre pixel, from the left edge.
    x: u32,
    /// Row of the centre pixel, from the top edge.
    y: u32,
    /// Side of the sampled square: 1, 3 or 5 (default 1).
    #[serde(default)]
    #[schemars(extend("enum" = [1, 3, 5]))]
    size: Option<u32>,
}

/// `pick.set`: any text the lenient parser reads.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetParams {
    /// The color, in any parsable format (`#3584E4`, `rgb(53 132 228)`, ...).
    value: String,
}

/// A model `pick.adjust` edits in.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AdjustModel {
    Rgb,
    Hsl,
    Hsv,
    Cmyk,
    Oklch,
}

impl From<AdjustModel> for Model {
    fn from(m: AdjustModel) -> Model {
        match m {
            AdjustModel::Rgb => Model::Rgb,
            AdjustModel::Hsl => Model::Hsl,
            AdjustModel::Hsv => Model::Hsv,
            AdjustModel::Cmyk => Model::Cmyk,
            AdjustModel::Oklch => Model::Oklch,
        }
    }
}

/// `pick.adjust`: one channel of one model, leaving the model's other channels exactly.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AdjustParams {
    /// The model to edit in; the current color moves to it first.
    model: AdjustModel,
    /// The channel's short name: `r g b`, `h s l`, `h s v`, `c m y k`, or `l c h`.
    channel: String,
    /// The new value. Hue is degrees and wraps; OKLCH chroma is `0..0.4`; the rest `0..1`.
    /// Out-of-range values clamp.
    value: f64,
    /// Drag key: edits sent with the same key in a row are one undo step.
    #[serde(default)]
    coalesce: Option<String>,
}

/// `pick.alpha.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AlphaParams {
    /// Opacity in `0..1`; out-of-range values clamp.
    value: f64,
    /// Drag key: edits sent with the same key in a row are one undo step.
    #[serde(default)]
    coalesce: Option<String>,
}

/// `pick.parse`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ParseParams {
    /// Text that holds a color somewhere.
    text: String,
}

/// `pick.format`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FormatParams {
    /// The format id: hex, rgb, rgb_percent, rgb_unit, hsl, hsv, oklch or cmyk.
    format: Format,
    /// A color to format instead of the current one, in any parsable format.
    #[serde(default)]
    color: Option<String>,
}

/// `pick.tints`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TintsParams {
    /// How many colors, lightest first, with the color in the middle (default 11, at most
    /// 256).
    #[serde(default)]
    steps: Option<u32>,
    /// A color to use instead of the current one, in any parsable format.
    #[serde(default)]
    color: Option<String>,
}

/// A harmony id for `pick.harmony`.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum HarmonyKind {
    /// The base and the opposite hue.
    Complement,
    /// The base and its neighbours 30 degrees either side.
    Analogous,
    /// Three hues evenly spaced.
    Triadic,
    /// The base and the two hues either side of its complement.
    Split,
}

impl HarmonyKind {
    fn harmony(self) -> Harmony {
        match self {
            HarmonyKind::Complement => Harmony::Complement,
            HarmonyKind::Analogous => Harmony::Analogous,
            HarmonyKind::Triadic => Harmony::Triadic,
            HarmonyKind::Split => Harmony::Split,
        }
    }

    fn id(self) -> &'static str {
        match self {
            HarmonyKind::Complement => "complement",
            HarmonyKind::Analogous => "analogous",
            HarmonyKind::Triadic => "triadic",
            HarmonyKind::Split => "split",
        }
    }
}

/// `pick.harmony`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HarmonyParams {
    /// complement, analogous, triadic or split.
    kind: HarmonyKind,
    /// A color to use instead of the current one, in any parsable format.
    #[serde(default)]
    color: Option<String>,
}

/// The current Pick state. See docs/commands.md for the shape.
fn get(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    Ok(session.pick().to_json())
}

/// Moves the current color to `next` as one undoable edit, and returns the new state. An
/// edit that changes nothing records nothing. Whether the edit joins a drag (and so keeps
/// "Was") is the Pick undo stack's answer, so a cleared, undone or redone stack starts fresh.
fn apply(session: &mut Session, next: ModelColor, key: Option<&str>) -> Result<Value, CmdError> {
    let before = session.pick().clone();
    if next != before.current() {
        let joins = session.undo().joins(History::Pick, key);
        let after = before.edited(next, joins);
        *session.pick_mut() = after.clone();
        session.record(Box::new(PickChange { before, after }));
    }
    Ok(session.pick().to_json())
}

fn set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: SetParams = parse_params(params)?;
    let color = parse(&p.value)?.color;
    let model = session.pick().current().model();
    apply(session, ModelColor::from_color(model, color), None)
}

fn adjust(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: AdjustParams = parse_params(params)?;
    let model = Model::from(p.model);
    let channels = model.channels();
    let index = channels
        .iter()
        .position(|c| c.name == p.channel)
        .ok_or_else(|| {
            let names: Vec<&str> = channels.iter().map(|c| c.name).collect();
            Error::bad_params(format!(
                "{} has no channel `{}`; it has {}",
                model_id(model),
                p.channel,
                names.join(", ")
            ))
        })?;
    let next = session
        .pick()
        .current()
        .to_model(model)
        .with_channel(index, p.value)?;
    apply(session, next, p.coalesce.as_deref())
}

fn alpha_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: AlphaParams = parse_params(params)?;
    let next = session.pick().current().with_alpha(p.value)?;
    apply(session, next, p.coalesce.as_deref())
}

fn can_revert(session: &Session, _: &Value) -> Result<(), Disabled> {
    let s = session.pick();
    if s.reverted().current() == s.current() {
        Err(Disabled::new("The color is already the \"Was\" color"))
    } else {
        Ok(())
    }
}

/// Restores the "Was" color, in the current model. "Was" itself stays.
fn revert(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    let before = session.pick().clone();
    let after = before.reverted();
    *session.pick_mut() = after.clone();
    session.record(Box::new(PickChange { before, after }));
    Ok(session.pick().to_json())
}

/// `{ format, hex, r, g, b, a, name }`: the color found and the format it was read as.
fn parse_color(_: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ParseParams = parse_params(params)?;
    let parsed = parse(&p.text)?;
    let mut out = color_json(parsed.color);
    if let Value::Object(map) = &mut out {
        map.insert("format".into(), json!(parsed.format));
    }
    Ok(out)
}

/// The color in `color`, or the current color.
fn color_or_current(session: &Session, color: Option<&str>) -> Result<Color, CmdError> {
    match color {
        Some(text) => Ok(parse(text)?.color),
        None => Ok(session.pick().color()),
    }
}

/// `{ format, text }`.
fn format_color(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: FormatParams = parse_params(params)?;
    let color = color_or_current(session, p.color.as_deref())?;
    Ok(json!({ "format": p.format, "text": p.format.write(color) }))
}

/// `{ formats: [{ id, label, example }] }`, the current color written in each format.
fn format_list(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    Ok(json!({ "formats": format::list(session.pick().color()) }))
}

/// `{ colors: [...] }`, lightest first.
fn tints_cmd(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: TintsParams = parse_params(params)?;
    let color = color_or_current(session, p.color.as_deref())?;
    let steps = usize::try_from(p.steps.unwrap_or(11)).unwrap_or(usize::MAX);
    let colors = tints::tints_and_shades(color, steps).map_err(|_| {
        Error::bad_params(format!(
            "steps must be at most {}, got {steps}",
            tints::MAX_STEPS
        ))
    })?;
    Ok(json!({ "colors": colors.into_iter().map(color_json).collect::<Vec<_>>() }))
}

/// `{ kind, colors: [...] }`, the base color first.
fn harmony(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: HarmonyParams = parse_params(params)?;
    let color = color_or_current(session, p.color.as_deref())?;
    let colors = p.kind.harmony().colors(color)?;
    Ok(json!({
        "kind": p.kind.id(),
        "colors": colors.into_iter().map(color_json).collect::<Vec<_>>(),
    }))
}

/// Samples a PNG. The centre pixel must be inside the image; a square that runs past an
/// edge averages only the pixels inside it, and `pixels` says how many that was.
fn sample_image(_: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: SampleImageParams = parse_params(params)?;
    let size = p.size.unwrap_or(1);
    if !SAMPLE_SIZES.contains(&size) {
        return Err(Error::bad_params(format!(
            "size must be 1, 3 or 5, got {size}"
        )));
    }
    let bytes = shade_fs::read(Path::new(&p.path))?.bytes;
    let image = RgbaImage::from_png(&bytes)?;
    if p.x >= image.width() || p.y >= image.height() {
        return Err(Error::bad_params(format!(
            "({}, {}) is outside the {}x{} image",
            p.x,
            p.y,
            image.width(),
            image.height()
        )));
    }
    let (color, pixels) = average(&image, p.x, p.y, size / 2)?;
    let mut out = color_json(color);
    if let Value::Object(map) = &mut out {
        map.insert("pixels".into(), json!(pixels));
    }
    Ok(out)
}

/// The average of the pixels within `radius` of `(cx, cy)` that lie inside the image, and
/// how many there were. Color channels are weighted by alpha, so a transparent pixel adds
/// no color; a fully transparent square averages its channels plainly.
fn average(image: &RgbaImage, cx: u32, cy: u32, radius: u32) -> Result<(Color, u32), Error> {
    let span = |c: u32| c.saturating_sub(radius)..=c.saturating_add(radius);
    let (mut sum, mut plain, mut alpha, mut n) = ([0.0f64; 3], [0.0f64; 3], 0.0f64, 0u32);
    for y in span(cy) {
        for x in span(cx) {
            let Some(px) = image.pixel(x, y) else {
                continue;
            };
            let rgb = [px.r(), px.g(), px.b()];
            for i in 0..3 {
                sum[i] += rgb[i] * px.a();
                plain[i] += rgb[i];
            }
            alpha += px.a();
            n += 1;
        }
    }
    if n == 0 {
        return Err(Error::internal("no pixels to sample"));
    }
    let count = f64::from(n);
    let [r, g, b] = if alpha > 0.0 {
        sum.map(|v| v / alpha)
    } else {
        plain.map(|v| v / count)
    };
    Ok((Color::new(r, g, b, alpha / count)?, n))
}

/// The starred copy formats, in slot order (`pick.starred_formats`). A value that does not
/// read falls back to the setting's default, which the settings store already enforces.
fn starred_formats(session: &Session) -> Vec<Format> {
    session
        .settings()
        .get("pick.starred_formats")
        .ok()
        .and_then(|v| serde_json::from_value::<Vec<Format>>(v).ok())
        .unwrap_or_default()
}

/// The format `pick.copy` uses: `format`, the `starred` slot, or the first starred format
/// (hex when none is starred).
fn copy_format(session: &Session, p: &CopyParams) -> Result<Format, Disabled> {
    let starred = starred_formats(session);
    match (p.format, p.starred) {
        (Some(f), _) => Ok(f),
        (None, Some(slot)) => starred
            .get(usize::from(slot).wrapping_sub(1))
            .copied()
            .ok_or_else(|| Disabled::new(format!("No format is starred in slot {slot}"))),
        (None, None) => Ok(starred.first().copied().unwrap_or(Format::Hex)),
    }
}

fn can_copy(session: &Session, params: &Value) -> Result<(), Disabled> {
    let p: CopyParams = parse_params(params).map_err(|e| Disabled::new(e.message))?;
    copy_format(session, &p).map(|_| ())
}

/// Writes `color` to the clipboard as text in `format`. `{ format, text }`.
fn write_clipboard(session: &mut Session, color: Color, format: Format) -> Result<Value, CmdError> {
    let text = format.write(color);
    session
        .platform()
        .clipboard()
        .write(ClipboardData::Text(text.clone()))?;
    Ok(json!({ "format": format, "text": text }))
}

/// `pick.copy`: the current color as text on the clipboard. `{ format, text }`.
fn copy(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CopyParams = parse_params(params)?;
    if p.format.is_some() && p.starred.is_some() {
        return Err(Error::bad_params("pass `format` or `starred`, not both"));
    }
    let format = copy_format(session, &p).map_err(Error::from)?;
    let color = session.pick().color();
    let out = write_clipboard(session, color, format)?;
    // The window says what went on the clipboard; without a window (the CLI) nothing queues.
    if let Some(text) = out.get("text").and_then(Value::as_str) {
        session.push_window_request(WindowRequest::Toast {
            message: format!("Copied {text}"),
        });
    }
    Ok(out)
}

/// `pick.paste`: sets the color from the text on the clipboard, as `pick.set` would.
fn paste(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    let text = match session.platform().clipboard().read()? {
        Some(ClipboardData::Text(text)) => text,
        _ => return Err(Error::not_found("the clipboard holds no text")),
    };
    let color = parse(&text)?.color;
    let model = session.pick().current().model();
    apply(session, ModelColor::from_color(model, color), None)
}

/// `pick.sample`: picks through the platform eyedropper. One pick by default; `multi` keeps
/// picking until the user cancels (or [`MAX_PICKS`]) and adds every color to the active
/// palette. A cancel before the first pick is `cancelled` and changes nothing.
fn sample(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: SampleParams = parse_params(params)?;
    if p.multi {
        palettes::require_active(session.config())?;
    }
    let mut picks = Vec::new();
    loop {
        match session.platform().sampler().pick() {
            Ok(color) => picks.push(color),
            Err(e) if e.code == ErrorCode::Cancelled && !picks.is_empty() => break,
            Err(e) => return Err(e),
        }
        if !p.multi || picks.len() >= MAX_PICKS {
            break;
        }
    }
    finish_picks(session, &picks, p.multi)
}

/// What every eyedropper pick does once it has its colors (`pick.sample`, the loupe), as one
/// undo step on the Pick stack:
///
/// 1. with `add`, adds the colors to the active palette;
/// 2. per `pick.after_pick`, copies the last color in the first starred format and asks the
///    UI to show the mini picker;
/// 3. records each color in "Picked today";
/// 4. sets the current color to the last one.
///
/// A failure in steps 1 or 2 changes nothing. Returns `{ color, picks, copied }`: the Pick
/// state, every color picked and `{ format, text }` or `null`.
pub(crate) fn finish_picks(
    session: &mut Session,
    picks: &[Color],
    add: bool,
) -> Result<Value, CmdError> {
    let Some(&last) = picks.last() else {
        return Ok(json!({
            "color": session.pick().to_json(),
            "picks": [],
            "copied": null,
        }));
    };
    if add {
        palettes::add_to_active(session, picks)?;
    }
    let after = session
        .settings()
        .get("pick.after_pick")
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let copied = if after.starts_with("copy") {
        let format = starred_formats(session)
            .first()
            .copied()
            .unwrap_or(Format::Hex);
        write_clipboard(session, last, format)?
    } else {
        Value::Null
    };
    palettes::record_picks(session, picks, SystemTime::now())?;
    let model = session.pick().current().model();
    apply(session, ModelColor::from_color(model, last), None)?;
    if after.ends_with("show") {
        session.push_window_request(WindowRequest::OpenTool {
            tool: Tool::PickMini,
        });
    }
    Ok(json!({
        "color": session.pick().to_json(),
        "picks": picks.iter().copied().map(color_json).collect::<Vec<_>>(),
        "copied": copied,
    }))
}

fn can_undo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::undo_enabled(session, TARGET)
}

fn can_redo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::redo_enabled(session, TARGET)
}

/// Undoes the newest Pick color step. `{ can_undo, can_redo }`.
fn undo(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    history::undo_command(session, TARGET)
}

/// Redoes the newest undone Pick color step. `{ can_undo, can_redo }`.
fn redo(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    history::redo_command(session, TARGET)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(c: [u8; 4]) -> Vec<u8> {
        c.to_vec()
    }

    #[test]
    fn copy_asks_the_window_for_a_copied_toast() {
        let mut s = Session::new().unwrap();
        s.execute("pick.copy", json!({ "format": "rgb" })).unwrap();
        assert!(s.take_window_requests().is_empty(), "no window, no toast");
        s.set_has_window(true);
        s.execute("pick.copy", json!({ "format": "rgb" })).unwrap();
        assert_eq!(
            s.take_window_requests(),
            [WindowRequest::Toast {
                message: "Copied rgb(53, 132, 228)".into()
            }]
        );
    }

    #[test]
    fn average_weights_color_by_alpha_and_counts_only_pixels_inside() {
        // 2x1: opaque red, transparent green.
        let pixels = [px([255, 0, 0, 255]), px([0, 255, 0, 0])].concat();
        let image = RgbaImage::new(2, 1, pixels).unwrap();
        let (c, n) = average(&image, 0, 0, 2).unwrap();
        assert_eq!(n, 2);
        assert_eq!(c.to_rgba8(), [255, 0, 0, 128]);
    }

    #[test]
    fn average_of_fully_transparent_pixels_is_plain() {
        let pixels = [px([200, 0, 0, 0]), px([0, 0, 100, 0])].concat();
        let image = RgbaImage::new(2, 1, pixels).unwrap();
        let (c, _) = average(&image, 1, 0, 1).unwrap();
        assert_eq!(c.to_rgba8(), [100, 0, 50, 0]);
    }
}
