//! The `snap.frame` area: frame settings and saved Looks (docs/commands.md, snap.frame).
//!
//! Each `snap.frame.*.set` applies one `Op::SetFrame` to the open document, one step on the
//! Doc undo stack; calls sent with the same `coalesce` key in a row (a slider drag) are one
//! step. A set that changes nothing records nothing. `snap.look.apply` sets every frame setting
//! in one step. Looks themselves live in the config file ([`crate::looks`]) and have no undo.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_core::{Color, Error};
use shade_doc::frame::Offset;
use shade_doc::style::{Opacity, Percent, Px};
use shade_doc::{
    Aspect, Background, Border, EmbeddedImage, FrameField, FrameSettings, Gradient, Op, Shadow,
};

use crate::looks;
use crate::session::Session;
use crate::snap::{self, needs_document};
use crate::spec::{
    CmdError, CommandSpec, Effect, History, Needs, NoParams, ParamsSpec, always, parse,
};

const fn frame_cmd(
    id: &'static str,
    label: &'static str,
    params: ParamsSpec,
    run: fn(&mut Session, &Value) -> Result<Value, CmdError>,
) -> CommandSpec {
    CommandSpec {
        id,
        label,
        menu: "",
        keys: &[],
        params,
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run,
    }
}

pub(crate) static COMMANDS: &[CommandSpec] = &[
    frame_cmd(
        "snap.frame.background.set",
        "Background",
        ParamsSpec::of::<BackgroundParams>(),
        background_set,
    ),
    frame_cmd(
        "snap.frame.padding.set",
        "Padding",
        ParamsSpec::of::<PaddingParams>(),
        padding_set,
    ),
    frame_cmd(
        "snap.frame.radius.set",
        "Corner radius",
        ParamsSpec::of::<RadiusParams>(),
        radius_set,
    ),
    frame_cmd(
        "snap.frame.shadow.set",
        "Shadow",
        ParamsSpec::of::<ShadowParams>(),
        shadow_set,
    ),
    frame_cmd(
        "snap.frame.border.set",
        "Border",
        ParamsSpec::of::<BorderParams>(),
        border_set,
    ),
    frame_cmd(
        "snap.frame.aspect.set",
        "Aspect ratio",
        ParamsSpec::of::<AspectParams>(),
        aspect_set,
    ),
    frame_cmd(
        "snap.frame.balance.set",
        "Auto balance",
        ParamsSpec::of::<BalanceParams>(),
        balance_set,
    ),
    CommandSpec {
        id: "snap.look.list",
        label: "List looks",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: look_list,
    },
    frame_cmd(
        "snap.look.apply",
        "Apply look",
        ParamsSpec::of::<LookParams>(),
        look_apply,
    ),
    CommandSpec {
        id: "snap.look.save",
        label: "Save look",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SaveParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: needs_document,
        run: look_save,
    },
    CommandSpec {
        id: "snap.look.delete",
        label: "Delete look",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<DeleteParams>(),
        effect: Effect::Destructive,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: look_delete,
    },
];

/// What fills the canvas behind the screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum BackgroundKind {
    /// Transparent.
    None,
    /// One `color`.
    Solid,
    /// A `gradient`.
    Gradient,
    /// An `image` (base64 PNG) or the image file at `path`.
    Image,
}

/// `snap.frame.background.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BackgroundParams {
    /// None, solid, gradient or image.
    kind: BackgroundKind,
    /// The color, for `solid`.
    #[serde(default)]
    color: Option<Color>,
    /// Type, angle and stops, for `gradient`.
    #[serde(default)]
    gradient: Option<Gradient>,
    /// A base64 PNG, for `image`.
    #[serde(default)]
    image: Option<EmbeddedImage>,
    /// A PNG, JPEG or WebP file to embed, for `image` (instead of `image`).
    #[serde(default)]
    path: Option<String>,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.padding.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PaddingParams {
    /// Padding as a percent of the screenshot's shorter side, `0..=100`.
    percent: Percent,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.radius.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RadiusParams {
    /// Corner radius in pixels.
    px: Px,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.shadow.set`. Fields left out keep their value.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShadowParams {
    /// Blur size in pixels; zero is no shadow.
    size: Px,
    /// Downward offset in pixels (negative is upward).
    #[serde(default)]
    offset: Option<Offset>,
    /// Opacity, `0..=1`.
    #[serde(default)]
    opacity: Option<Opacity>,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.border.set`. A color left out keeps its value.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BorderParams {
    /// Width in pixels; zero is no border.
    width: Px,
    /// Color.
    #[serde(default)]
    color: Option<Color>,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.aspect.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AspectParams {
    /// `auto` or `"W:H"`. Only adds canvas, never crops.
    ratio: Aspect,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.frame.balance.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BalanceParams {
    /// Even out uneven margins.
    on: bool,
    /// Calls with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.look.apply`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LookParams {
    /// The Look, by name (ignoring case).
    name: String,
}

/// `snap.look.save`: the open document's frame as a Look.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveParams {
    /// The Look's name.
    name: String,
    /// Needed to replace a Look of the same name, which cannot be restored.
    #[serde(default)]
    confirm: bool,
}

/// `snap.look.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteParams {
    /// The Look, by name (ignoring case).
    name: String,
    /// Must be true: a deleted Look cannot be restored.
    #[serde(default)]
    #[allow(dead_code)] // the execute contract checks it from the raw params
    confirm: bool,
}

/// The open document's frame, or the `disabled` error `needs_document` gives.
fn frame(session: &Session) -> Result<&FrameSettings, Error> {
    session
        .snap()
        .document()
        .map(|d| d.frame())
        .ok_or_else(|| Error::new(shade_core::ErrorCode::Disabled, "No image is open"))
}

/// Applies `field` unless it changes nothing, and returns the document state.
fn set(session: &mut Session, field: FrameField) -> Result<Value, CmdError> {
    if !same(frame(session)?, &field) {
        snap::apply(session, Op::SetFrame(field))?;
    }
    Ok(session.snap().to_json())
}

fn same(f: &FrameSettings, field: &FrameField) -> bool {
    match field {
        FrameField::Background(v) => f.background == *v,
        FrameField::Padding(v) => f.padding == *v,
        FrameField::Radius(v) => f.radius == *v,
        FrameField::Shadow(v) => f.shadow == *v,
        FrameField::Border(v) => f.border == *v,
        FrameField::Aspect(v) => f.aspect == *v,
        FrameField::Balance(v) => f.balance == *v,
    }
}

fn background_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: BackgroundParams = parse(params)?;
    let given = [
        ("color", p.color.is_some()),
        ("gradient", p.gradient.is_some()),
        ("image", p.image.is_some()),
        ("path", p.path.is_some()),
    ];
    let (kind, allowed): (&str, &[&str]) = match p.kind {
        BackgroundKind::None => ("none", &[]),
        BackgroundKind::Solid => ("solid", &["color"]),
        BackgroundKind::Gradient => ("gradient", &["gradient"]),
        BackgroundKind::Image => ("image", &["image", "path"]),
    };
    if let Some((field, _)) = given.iter().find(|(f, g)| *g && !allowed.contains(f)) {
        return Err(Error::bad_params(format!(
            "`{field}` does not go with a {kind} background"
        )));
    }
    let need = |field: &str| Error::bad_params(format!("a {kind} background needs {field}"));
    let bg = match p.kind {
        BackgroundKind::None => Background::None,
        BackgroundKind::Solid => Background::Solid {
            color: p.color.ok_or_else(|| need("`color`"))?,
        },
        BackgroundKind::Gradient => Background::Gradient {
            gradient: p.gradient.ok_or_else(|| need("`gradient`"))?,
        },
        BackgroundKind::Image => {
            let image = match (p.image, p.path) {
                (Some(image), None) => image,
                (None, Some(path)) => read_image(Path::new(&path))?,
                (Some(_), Some(_)) => {
                    return Err(Error::bad_params("give `image` or `path`, not both"));
                }
                (None, None) => return Err(need("`image` or `path`")),
            };
            Background::Image { image }
        }
    };
    set(session, FrameField::Background(bg))
}

/// Reads a background image file through the same decoders as `snap.open`. A `.shade` file
/// is refused: its screenshot is not meant as a backdrop.
fn read_image(path: &Path) -> Result<EmbeddedImage, Error> {
    let (doc, format) = snap::read_file(path)?;
    if format == snap::SourceFormat::Shade {
        return Err(Error::bad_params(format!(
            "{} is a .shade document; a background is a PNG, JPEG or WebP image",
            path.display()
        )));
    }
    Ok(doc.source().clone())
}

fn padding_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: PaddingParams = parse(params)?;
    set(session, FrameField::Padding(p.percent))
}

fn radius_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: RadiusParams = parse(params)?;
    set(session, FrameField::Radius(p.px))
}

fn shadow_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ShadowParams = parse(params)?;
    let mut shadow: Shadow = frame(session)?.shadow;
    shadow.size = p.size;
    if let Some(offset) = p.offset {
        shadow.offset = offset;
    }
    if let Some(opacity) = p.opacity {
        shadow.opacity = opacity;
    }
    set(session, FrameField::Shadow(shadow))
}

fn border_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: BorderParams = parse(params)?;
    let mut border: Border = frame(session)?.border;
    border.width = p.width;
    if let Some(color) = p.color {
        border.color = color;
    }
    set(session, FrameField::Border(border))
}

fn aspect_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: AspectParams = parse(params)?;
    set(session, FrameField::Aspect(p.ratio))
}

fn balance_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: BalanceParams = parse(params)?;
    set(session, FrameField::Balance(p.on))
}

fn look_list(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let default = looks::default_name(session);
    let (list, problems) = looks::read(session.config());
    let items: Vec<Value> = list.iter().map(|l| l.to_json(&default)).collect();
    let mut out = json!({ "looks": items, "default_look": default });
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    Ok(out)
}

fn look_apply(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: LookParams = parse(params)?;
    let look = looks::find(session.config(), &p.name)?;
    if *frame(session)? != look.frame {
        snap::apply(session, looks::frame_op(look.frame))?;
    }
    let mut out = session.snap().to_json();
    out["look"] = json!(look.name);
    Ok(out)
}

fn look_save(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: SaveParams = parse(params)?;
    let frame = frame(session)?.clone();
    let (look, replaced) = looks::save(session.config_mut(), &p.name, &frame, p.confirm)?;
    let default = looks::default_name(session);
    let mut out = look.to_json(&default);
    out["replaced"] = json!(replaced);
    Ok(out)
}

fn look_delete(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: DeleteParams = parse(params)?;
    let name = looks::delete(session.config_mut(), &p.name)?;
    Ok(json!({ "deleted": name }))
}
