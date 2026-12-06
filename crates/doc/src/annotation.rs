//! Annotations: an id plus a [`Shape`], one variant per kind, with geometry in source-image
//! pixels and a typed style.
//!
//! Geometry is never relative to the frame, the crop or the rotation, so frame changes never
//! misalign an annotation (docs/architecture.md §6). Coordinates may lie outside the image;
//! core's `Point` and `Rect` keep them finite and within `MAX_COORD`.

use std::borrow::Cow;

use anchan_core::{AnnotationId, Point, Rect, ValueError};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::style::{
    ArrowStyle, HideStyle, LineStyle, NumberStyle, ShapeStyle, StrokeStyle, TextStyle,
};

/// The most points one pen or highlighter stroke may hold.
pub const MAX_POINTS: usize = 100_000;

/// The longest annotation text, in bytes.
pub const MAX_TEXT_LEN: usize = 64 * 1024;

/// One annotation in a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    /// Unique within its document.
    pub id: AnnotationId,
    /// What is drawn, where, and how.
    pub shape: Shape,
}

/// The kinds of annotation, as named in `snap.annot.add`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationKind {
    /// Freehand stroke.
    Pen,
    /// Translucent wide stroke.
    Highlighter,
    /// Straight line.
    Line,
    /// Line with heads.
    Arrow,
    /// Rectangle.
    Rect,
    /// Ellipse inside a rectangle.
    Oval,
    /// Multi-line text.
    Text,
    /// Numbered step badge.
    Number,
    /// Blur, pixelate or redact.
    Hide,
}

impl AnnotationKind {
    /// Every kind, in toolbar order.
    pub const ALL: [AnnotationKind; 9] = [
        AnnotationKind::Pen,
        AnnotationKind::Highlighter,
        AnnotationKind::Line,
        AnnotationKind::Arrow,
        AnnotationKind::Rect,
        AnnotationKind::Oval,
        AnnotationKind::Text,
        AnnotationKind::Number,
        AnnotationKind::Hide,
    ];
}

/// The points of a freehand stroke: 1 to [`MAX_POINTS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Point>", into = "Vec<Point>")]
pub struct Points(Vec<Point>);

impl Points {
    /// Checked points.
    pub fn new(points: Vec<Point>) -> Result<Self, ValueError> {
        if points.is_empty() || points.len() > MAX_POINTS {
            return Err(ValueError::OutOfRange);
        }
        Ok(Points(points))
    }

    /// The points, in drawing order.
    pub fn as_slice(&self) -> &[Point] {
        &self.0
    }
}

impl TryFrom<Vec<Point>> for Points {
    type Error = ValueError;
    fn try_from(v: Vec<Point>) -> Result<Self, ValueError> {
        Points::new(v)
    }
}

impl From<Points> for Vec<Point> {
    fn from(v: Points) -> Vec<Point> {
        v.0
    }
}

impl JsonSchema for Points {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Points")
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let item = generator.subschema_for::<Point>();
        json_schema!({ "type": "array", "items": item, "minItems": 1, "maxItems": MAX_POINTS })
    }
}

/// Annotation text: at most [`MAX_TEXT_LEN`] bytes. Newlines and tabs are kept; other control
/// characters are refused.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Text(String);

impl Text {
    /// Checked text.
    pub fn new(text: impl Into<String>) -> Result<Self, ValueError> {
        let text = text.into();
        let bad = |c: char| c.is_control() && c != '\n' && c != '\t';
        if text.len() > MAX_TEXT_LEN || text.chars().any(bad) {
            return Err(ValueError::OutOfRange);
        }
        Ok(Text(text))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Text {
    type Error = ValueError;
    fn try_from(v: String) -> Result<Self, ValueError> {
        Text::new(v)
    }
}

impl From<Text> for String {
    fn from(v: Text) -> String {
        v.0
    }
}

impl JsonSchema for Text {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Text")
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "maxLength": MAX_TEXT_LEN })
    }
}

/// An annotation's geometry and style. Serialized with a `kind` tag:
/// `{"kind": "rect", "rect": {...}, "style": {...}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// Freehand stroke through `points`.
    Pen {
        /// The stroke's points.
        points: Points,
        /// Color and width.
        style: StrokeStyle,
    },
    /// Translucent wide stroke through `points`.
    Highlighter {
        /// The stroke's points.
        points: Points,
        /// Color and width.
        style: StrokeStyle,
    },
    /// Straight line from `start` to `end`.
    Line {
        /// First end.
        start: Point,
        /// Second end.
        end: Point,
        /// The stroke.
        style: LineStyle,
    },
    /// Arrow from `start` to `end`, bent through `control` when the path is curved.
    Arrow {
        /// Tail.
        start: Point,
        /// Tip.
        end: Point,
        /// Curve control point, `None` for the default bend.
        control: Option<Point>,
        /// Stroke, heads and path.
        style: ArrowStyle,
    },
    /// Rectangle.
    Rect {
        /// Bounds.
        rect: Rect,
        /// Stroke, fill and corner radius.
        style: ShapeStyle,
    },
    /// Ellipse inscribed in `rect`.
    Oval {
        /// Bounds.
        rect: Rect,
        /// Stroke and fill.
        style: ShapeStyle,
    },
    /// Text whose first line starts at `origin` (top left of the text box).
    Text {
        /// Top left of the text box.
        origin: Point,
        /// The text, possibly multi-line.
        text: Text,
        /// Font, color and background.
        style: TextStyle,
    },
    /// Numbered step badge centered on `center`. Its number is its position among the
    /// document's number badges (see `Document::number_of`), so removing one renumbers the
    /// rest.
    Number {
        /// Badge center.
        center: Point,
        /// Colors and size.
        style: NumberStyle,
    },
    /// Blur, pixelate or redact over `rect`, sampled live from the source pixels.
    Hide {
        /// Bounds.
        rect: Rect,
        /// Mode, strength and outline.
        style: HideStyle,
    },
}

impl Shape {
    /// The kind of this shape.
    pub fn kind(&self) -> AnnotationKind {
        match self {
            Shape::Pen { .. } => AnnotationKind::Pen,
            Shape::Highlighter { .. } => AnnotationKind::Highlighter,
            Shape::Line { .. } => AnnotationKind::Line,
            Shape::Arrow { .. } => AnnotationKind::Arrow,
            Shape::Rect { .. } => AnnotationKind::Rect,
            Shape::Oval { .. } => AnnotationKind::Oval,
            Shape::Text { .. } => AnnotationKind::Text,
            Shape::Number { .. } => AnnotationKind::Number,
            Shape::Hide { .. } => AnnotationKind::Hide,
        }
    }

    /// The same shape moved by `(dx, dy)`. Fails when any coordinate would leave the core
    /// geometry bounds, so a move never produces an invalid shape.
    pub fn translated(&self, dx: f64, dy: f64) -> Result<Shape, ValueError> {
        let p = |p: Point| Point::new(p.x() + dx, p.y() + dy);
        let r = |r: Rect| Rect::new(r.x() + dx, r.y() + dy, r.width(), r.height());
        let mut out = self.clone();
        match &mut out {
            Shape::Pen { points, .. } | Shape::Highlighter { points, .. } => {
                let moved = points
                    .0
                    .iter()
                    .map(|&q| p(q))
                    .collect::<Result<Vec<_>, _>>()?;
                points.0 = moved;
            }
            Shape::Line { start, end, .. } => {
                *start = p(*start)?;
                *end = p(*end)?;
            }
            Shape::Arrow {
                start,
                end,
                control,
                ..
            } => {
                *start = p(*start)?;
                *end = p(*end)?;
                if let Some(c) = control {
                    *c = p(*c)?;
                }
            }
            Shape::Rect { rect, .. } | Shape::Oval { rect, .. } | Shape::Hide { rect, .. } => {
                *rect = r(*rect)?;
            }
            Shape::Text { origin, .. } => *origin = p(*origin)?,
            Shape::Number { center, .. } => *center = p(*center)?,
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::StrokeStyle;

    fn pt(x: f64, y: f64) -> Point {
        Point::new(x, y).unwrap()
    }

    #[test]
    fn shapes_serialize_with_a_kind_tag_and_refuse_unknown_fields() {
        let shape = Shape::Number {
            center: pt(1.0, 2.0),
            style: NumberStyle::default(),
        };
        let json = serde_json::to_string(&shape).unwrap();
        assert!(
            json.starts_with(r#"{"kind":"number","center":{"x":1.0,"y":2.0}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Shape>(&json).unwrap(), shape);
        let extra = json.replacen(r#""kind":"number","#, r#""kind":"number","z":1,"#, 1);
        assert!(serde_json::from_str::<Shape>(&extra).is_err());
        let unknown = json.replacen("number", "sparkle", 1);
        assert!(serde_json::from_str::<Shape>(&unknown).is_err());
    }

    #[test]
    fn points_and_text_are_bounded() {
        assert!(Points::new(Vec::new()).is_err());
        assert!(Points::new(vec![Point::ZERO; MAX_POINTS + 1]).is_err());
        assert!(Points::new(vec![Point::ZERO; 3]).is_ok());
        assert!(serde_json::from_str::<Points>("[]").is_err());
        assert!(Text::new("two\nlines\tok").is_ok());
        assert!(Text::new("bell\u{7}").is_err());
        assert!(Text::new("x".repeat(MAX_TEXT_LEN + 1)).is_err());
    }

    #[test]
    fn translate_moves_every_point_and_refuses_overflow() {
        let pen = Shape::Pen {
            points: Points::new(vec![pt(0.0, 0.0), pt(5.0, 5.0)]).unwrap(),
            style: StrokeStyle::pen(),
        };
        let Shape::Pen { points, .. } = pen.translated(1.0, -1.0).unwrap() else {
            unreachable!()
        };
        assert_eq!(points.as_slice(), &[pt(1.0, -1.0), pt(6.0, 4.0)]);
        assert_eq!(pen.translated(1e300, 0.0), Err(ValueError::OutOfRange));
        assert!(pen.translated(f64::NAN, 0.0).is_err());
        assert_eq!(pen.kind(), AnnotationKind::Pen);
    }
}
