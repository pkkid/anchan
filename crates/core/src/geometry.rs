//! Geometry in f64 physical pixels, plus a display scale factor.
//!
//! [`Point`], [`Size`] and [`Rect`] always hold physical pixels (screen or source-image
//! pixels). Logical values (what a toolkit calls points) only exist at the boundary, through
//! [`ScaleFactor`].
//!
//! Every value is checked when it is built or deserialized: coordinates are finite and no larger
//! than [`MAX_COORD`] in magnitude, sizes are never negative, and scale factors lie in
//! [`ScaleFactor::MIN`]..=[`ScaleFactor::MAX`]. Because of these bounds, sums such as
//! [`Rect::right`] stay finite and the integer conversions cannot overflow.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::ValueError;

/// Largest coordinate or length magnitude accepted, in physical pixels (2^30).
///
/// Far beyond any real screen or image, small enough that `x + width` fits an `i32`.
pub const MAX_COORD: f64 = 1_073_741_824.0;

/// The corner radius of a rounded hide, in source pixels (at most half the shorter side). The
/// renderer draws it and the canvas hit-tests it, so both share this one value.
pub const HIDE_CORNER_RADIUS: f64 = 10.0;

fn coord(v: f64) -> Result<f64, ValueError> {
    if !v.is_finite() {
        Err(ValueError::NotFinite)
    } else if v.abs() > MAX_COORD {
        Err(ValueError::OutOfRange)
    } else {
        Ok(v)
    }
}

fn length(v: f64) -> Result<f64, ValueError> {
    let v = coord(v)?;
    if v < 0.0 {
        Err(ValueError::Negative)
    } else {
        Ok(v)
    }
}

/// A position in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawPoint", deny_unknown_fields)]
pub struct Point {
    x: f64,
    y: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Point")]
struct RawPoint {
    #[schemars(range(min = -MAX_COORD, max = MAX_COORD))]
    x: f64,
    #[schemars(range(min = -MAX_COORD, max = MAX_COORD))]
    y: f64,
}

impl TryFrom<RawPoint> for Point {
    type Error = ValueError;
    fn try_from(raw: RawPoint) -> Result<Self, ValueError> {
        Point::new(raw.x, raw.y)
    }
}

impl Point {
    /// The origin.
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    /// A point, if both coordinates are finite and within [`MAX_COORD`].
    pub fn new(x: f64, y: f64) -> Result<Self, ValueError> {
        Ok(Point {
            x: coord(x)?,
            y: coord(y)?,
        })
    }

    /// A point from logical coordinates at the given scale.
    pub fn from_logical(x: f64, y: f64, scale: ScaleFactor) -> Result<Self, ValueError> {
        Point::new(scale.to_physical(x)?, scale.to_physical(y)?)
    }

    /// Horizontal position.
    pub fn x(self) -> f64 {
        self.x
    }

    /// Vertical position.
    pub fn y(self) -> f64 {
        self.y
    }
}

/// A width and height in physical pixels, never negative.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawSize", deny_unknown_fields)]
pub struct Size {
    width: f64,
    height: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Size")]
struct RawSize {
    #[schemars(range(min = 0.0, max = MAX_COORD))]
    width: f64,
    #[schemars(range(min = 0.0, max = MAX_COORD))]
    height: f64,
}

impl TryFrom<RawSize> for Size {
    type Error = ValueError;
    fn try_from(raw: RawSize) -> Result<Self, ValueError> {
        Size::new(raw.width, raw.height)
    }
}

impl Size {
    /// An empty size.
    pub const ZERO: Size = Size {
        width: 0.0,
        height: 0.0,
    };

    /// A size, if both lengths are finite, not negative and within [`MAX_COORD`].
    pub fn new(width: f64, height: f64) -> Result<Self, ValueError> {
        Ok(Size {
            width: length(width)?,
            height: length(height)?,
        })
    }

    /// A size from logical lengths at the given scale.
    pub fn from_logical(width: f64, height: f64, scale: ScaleFactor) -> Result<Self, ValueError> {
        Size::new(scale.to_physical(width)?, scale.to_physical(height)?)
    }

    /// Width.
    pub fn width(self) -> f64 {
        self.width
    }

    /// Height.
    pub fn height(self) -> f64 {
        self.height
    }

    /// True when either length is zero.
    pub fn is_empty(self) -> bool {
        self.width == 0.0 || self.height == 0.0
    }
}

/// An axis-aligned rectangle in physical pixels: a top-left corner and a size.
///
/// Lengths are at most [`MAX_COORD`], so the edges ([`Rect::right`], [`Rect::bottom`]) stay
/// within `2 * MAX_COORD`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawRect", deny_unknown_fields)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Rect")]
struct RawRect {
    #[schemars(range(min = -MAX_COORD, max = MAX_COORD))]
    x: f64,
    #[schemars(range(min = -MAX_COORD, max = MAX_COORD))]
    y: f64,
    #[schemars(range(min = 0.0, max = MAX_COORD))]
    width: f64,
    #[schemars(range(min = 0.0, max = MAX_COORD))]
    height: f64,
}

impl TryFrom<RawRect> for Rect {
    type Error = ValueError;
    fn try_from(raw: RawRect) -> Result<Self, ValueError> {
        Rect::new(raw.x, raw.y, raw.width, raw.height)
    }
}

impl Rect {
    /// A rectangle from its top-left corner and size, checked like [`Point`] and [`Size`].
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Result<Self, ValueError> {
        Ok(Rect::from_origin_size(
            Point::new(x, y)?,
            Size::new(width, height)?,
        ))
    }

    /// A rectangle from an already checked corner and size.
    pub fn from_origin_size(origin: Point, size: Size) -> Self {
        Rect {
            x: origin.x,
            y: origin.y,
            width: size.width,
            height: size.height,
        }
    }

    /// The rectangle spanned by two opposite corners, in any order (a drag from `a` to `b`).
    ///
    /// Fails when the span is wider or taller than [`MAX_COORD`].
    pub fn from_corners(a: Point, b: Point) -> Result<Self, ValueError> {
        Rect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        )
    }

    /// A rectangle from logical values at the given scale.
    pub fn from_logical(
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        scale: ScaleFactor,
    ) -> Result<Self, ValueError> {
        Ok(Rect::from_origin_size(
            Point::from_logical(x, y, scale)?,
            Size::from_logical(width, height, scale)?,
        ))
    }

    /// Top-left corner.
    pub fn origin(self) -> Point {
        Point {
            x: self.x,
            y: self.y,
        }
    }

    /// Width and height.
    pub fn size(self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    /// Left edge.
    pub fn x(self) -> f64 {
        self.x
    }

    /// Top edge.
    pub fn y(self) -> f64 {
        self.y
    }

    /// Width.
    pub fn width(self) -> f64 {
        self.width
    }

    /// Height.
    pub fn height(self) -> f64 {
        self.height
    }

    /// Right edge (`x + width`).
    pub fn right(self) -> f64 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// True when the width or height is zero.
    pub fn is_empty(self) -> bool {
        self.size().is_empty()
    }

    /// True when `p` lies inside, counting the top and left edges but not the bottom and right.
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    /// The overlap of two rectangles, or `None` when they do not overlap.
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= x || bottom <= y {
            return None;
        }
        Some(Rect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    /// The smallest whole-pixel rectangle that covers this one (edges rounded outward).
    ///
    /// Never fails: the bounds on [`Rect`] keep every edge inside `i32`.
    pub fn to_pixel_rect(self) -> PixelRect {
        // Edges lie within [-MAX_COORD, 2 * MAX_COORD] (2^31 at most), so they fit i64
        // exactly, the left and top edges fit i32, and the lengths fit u32.
        let left = self.x.floor() as i64;
        let top = self.y.floor() as i64;
        let right = self.right().ceil() as i64;
        let bottom = self.bottom().ceil() as i64;
        PixelRect {
            x: left as i32,
            y: top as i32,
            // A zero length stays zero, so an empty rect never becomes a 1 px crop.
            width: if self.width == 0.0 {
                0
            } else {
                (right - left) as u32
            },
            height: if self.height == 0.0 {
                0
            } else {
                (bottom - top) as u32
            },
        }
    }
}

/// A rectangle on the integer pixel grid, for crops and buffer access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PixelRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl PixelRect {
    /// The same rectangle in f64, if it fits the [`Rect`] bounds.
    pub fn to_rect(self) -> Result<Rect, ValueError> {
        Rect::new(
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.width),
            f64::from(self.height),
        )
    }
}

/// Physical pixels per logical pixel, such as 1.0, 1.25 or 2.0.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawScale", into = "f64")]
pub struct ScaleFactor(f64);

#[derive(Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(rename = "ScaleFactor")]
struct RawScale(#[schemars(range(min = ScaleFactor::MIN, max = ScaleFactor::MAX))] f64);

impl TryFrom<RawScale> for ScaleFactor {
    type Error = ValueError;
    fn try_from(raw: RawScale) -> Result<Self, ValueError> {
        ScaleFactor::new(raw.0)
    }
}

impl TryFrom<f64> for ScaleFactor {
    type Error = ValueError;
    fn try_from(v: f64) -> Result<Self, ValueError> {
        ScaleFactor::new(v)
    }
}

impl From<ScaleFactor> for f64 {
    fn from(s: ScaleFactor) -> f64 {
        s.0
    }
}

impl Default for ScaleFactor {
    fn default() -> Self {
        ScaleFactor::ONE
    }
}

impl ScaleFactor {
    /// No scaling.
    pub const ONE: ScaleFactor = ScaleFactor(1.0);
    /// Smallest accepted factor.
    pub const MIN: f64 = 0.125;
    /// Largest accepted factor.
    pub const MAX: f64 = 16.0;

    /// A scale factor, if it is finite and within [`Self::MIN`]..=[`Self::MAX`].
    pub fn new(v: f64) -> Result<Self, ValueError> {
        if !v.is_finite() {
            Err(ValueError::NotFinite)
        } else if !(Self::MIN..=Self::MAX).contains(&v) {
            Err(ValueError::OutOfRange)
        } else {
            Ok(ScaleFactor(v))
        }
    }

    /// The factor as a number.
    pub fn get(self) -> f64 {
        self.0
    }

    /// Logical to physical (`logical * factor`), checked against [`MAX_COORD`].
    pub fn to_physical(self, logical: f64) -> Result<f64, ValueError> {
        coord(coord(logical)? * self.0)
    }

    /// Physical to logical (`physical / factor`), checked against [`MAX_COORD`].
    pub fn to_logical(self, physical: f64) -> Result<f64, ValueError> {
        coord(coord(physical)? / self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTILE: [f64; 7] = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        1e300,
        MAX_COORD * 2.0,
    ];

    #[test]
    fn hostile_coordinates_are_rejected() {
        for v in HOSTILE {
            assert!(Point::new(v, 0.0).is_err(), "{v}");
            assert!(Point::new(0.0, v).is_err(), "{v}");
            assert!(Size::new(v, 1.0).is_err(), "{v}");
            assert!(Size::new(1.0, v).is_err(), "{v}");
            assert!(Rect::new(v, 0.0, 1.0, 1.0).is_err(), "{v}");
            assert!(Rect::new(0.0, 0.0, 1.0, v).is_err(), "{v}");
            assert!(ScaleFactor::new(v).is_err(), "{v}");
        }
        assert_eq!(Point::new(f64::NAN, 0.0), Err(ValueError::NotFinite));
        assert_eq!(Point::new(1e300, 0.0), Err(ValueError::OutOfRange));
    }

    #[test]
    fn sizes_reject_negative_lengths() {
        assert_eq!(Size::new(-1.0, 1.0), Err(ValueError::Negative));
        assert_eq!(Rect::new(0.0, 0.0, 1.0, -0.5), Err(ValueError::Negative));
        assert!(Size::new(-0.0, 0.0).is_ok());
        assert!(Point::new(-5.0, -MAX_COORD).is_ok());
    }

    #[test]
    fn extreme_rects_keep_finite_edges_and_fit_pixels() {
        let r = Rect::new(MAX_COORD, MAX_COORD, MAX_COORD, MAX_COORD).unwrap();
        assert!(r.right().is_finite());
        assert_eq!(r.right(), 2.0 * MAX_COORD);
        let p = r.to_pixel_rect();
        assert_eq!(p.x, 1 << 30);
        assert_eq!(p.width, 1 << 30);

        let r = Rect::new(-MAX_COORD, -MAX_COORD, MAX_COORD, MAX_COORD).unwrap();
        let p = r.to_pixel_rect();
        assert_eq!(p.x, -(1 << 30));
        assert_eq!(p.width, 1 << 30);
    }

    #[test]
    fn pixel_rect_rounds_outward() {
        let r = Rect::new(1.5, -0.5, 2.0, 1.0).unwrap();
        assert_eq!(
            r.to_pixel_rect(),
            PixelRect {
                x: 1,
                y: -1,
                width: 3,
                height: 2
            }
        );
        let empty = Rect::new(1.5, 2.5, 0.0, 0.0).unwrap().to_pixel_rect();
        assert_eq!((empty.width, empty.height), (0, 0));
        let flat = Rect::new(1.5, 2.5, 2.0, 0.0).unwrap().to_pixel_rect();
        assert_eq!((flat.width, flat.height), (3, 0));
        let whole = PixelRect {
            x: 3,
            y: 4,
            width: 5,
            height: 6,
        };
        assert_eq!(whole.to_rect().unwrap().to_pixel_rect(), whole);
    }

    #[test]
    fn pixel_rect_outside_bounds_does_not_convert() {
        let huge = PixelRect {
            x: i32::MIN,
            y: 0,
            width: u32::MAX,
            height: 1,
        };
        assert_eq!(huge.to_rect(), Err(ValueError::OutOfRange));
    }

    #[test]
    fn from_corners_normalises_any_drag() {
        let a = Point::new(10.0, 2.0).unwrap();
        let b = Point::new(4.0, 8.0).unwrap();
        let r = Rect::from_corners(a, b).unwrap();
        assert_eq!(r, Rect::new(4.0, 2.0, 6.0, 6.0).unwrap());
        assert_eq!(Rect::from_corners(b, a).unwrap(), r);

        let far = Rect::from_corners(
            Point::new(-MAX_COORD, -MAX_COORD).unwrap(),
            Point::new(MAX_COORD, MAX_COORD).unwrap(),
        );
        assert_eq!(far, Err(ValueError::OutOfRange));
        let edge = Rect::from_corners(
            Point::new(0.0, -MAX_COORD).unwrap(),
            Point::new(MAX_COORD, 0.0).unwrap(),
        )
        .unwrap();
        let json = serde_json::to_string(&edge).unwrap();
        assert_eq!(serde_json::from_str::<Rect>(&json).unwrap(), edge);
    }

    #[test]
    fn contains_and_intersect() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0).unwrap();
        let b = Rect::new(5.0, 5.0, 10.0, 10.0).unwrap();
        assert!(a.contains(Point::ZERO));
        assert!(!a.contains(Point::new(10.0, 5.0).unwrap()));
        assert_eq!(a.intersect(b), Some(Rect::new(5.0, 5.0, 5.0, 5.0).unwrap()));
        let c = Rect::new(10.0, 0.0, 1.0, 1.0).unwrap();
        assert_eq!(a.intersect(c), None);
        assert!(Rect::default().is_empty());
    }

    #[test]
    fn scale_conversions_are_checked() {
        let s = ScaleFactor::new(2.0).unwrap();
        assert_eq!(s.to_physical(1.5), Ok(3.0));
        assert_eq!(s.to_logical(3.0), Ok(1.5));
        assert_eq!(s.to_physical(MAX_COORD), Err(ValueError::OutOfRange));
        assert_eq!(s.to_physical(f64::NAN), Err(ValueError::NotFinite));
        let tiny = ScaleFactor::new(ScaleFactor::MIN).unwrap();
        assert_eq!(tiny.to_logical(MAX_COORD), Err(ValueError::OutOfRange));
        assert_eq!(ScaleFactor::new(0.0), Err(ValueError::OutOfRange));
        assert_eq!(ScaleFactor::try_from(2.0), Ok(s));
        assert_eq!(ScaleFactor::new(-1.0), Err(ValueError::OutOfRange));
        let r = Rect::from_logical(1.0, 2.0, 3.0, 4.0, ScaleFactor::new(1.25).unwrap()).unwrap();
        assert_eq!(r, Rect::new(1.25, 2.5, 3.75, 5.0).unwrap());
    }

    #[test]
    fn serde_round_trips_and_validates() {
        let r = Rect::new(1.0, 2.0, 3.0, 4.0).unwrap();
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, r#"{"x":1.0,"y":2.0,"width":3.0,"height":4.0}"#);
        assert_eq!(serde_json::from_str::<Rect>(&json).unwrap(), r);

        let bad = [
            r#"{"x":1e300,"y":0}"#,
            r#"{"x":0,"y":0,"z":0}"#,
            r#"{"x":0}"#,
        ];
        for json in bad {
            assert!(serde_json::from_str::<Point>(json).is_err(), "{json}");
        }
        assert!(serde_json::from_str::<Size>(r#"{"width":-1,"height":1}"#).is_err());
        assert!(serde_json::from_str::<ScaleFactor>("0").is_err());
        assert_eq!(
            serde_json::from_str::<ScaleFactor>("1.5").unwrap().get(),
            1.5
        );
        assert_eq!(serde_json::to_string(&ScaleFactor::ONE).unwrap(), "1.0");
    }

    #[test]
    fn schemas_use_the_public_names() {
        let schema = serde_json::to_value(schemars::schema_for!(Rect)).unwrap();
        assert_eq!(schema["title"], "Rect");
        for field in ["x", "y", "width", "height"] {
            assert!(schema["properties"].get(field).is_some(), "{field}");
        }
        assert_eq!(schema["additionalProperties"], false);
    }

    #[test]
    fn schema_bounds_match_the_constructors() {
        let rect = serde_json::to_value(schemars::schema_for!(Rect)).unwrap();
        assert_eq!(rect["properties"]["x"]["minimum"], -MAX_COORD);
        assert_eq!(rect["properties"]["x"]["maximum"], MAX_COORD);
        assert_eq!(rect["properties"]["width"]["minimum"], 0.0);
        assert_eq!(rect["properties"]["height"]["maximum"], MAX_COORD);
        let size = serde_json::to_value(schemars::schema_for!(Size)).unwrap();
        assert_eq!(size["properties"]["width"]["minimum"], 0.0);
        let scale = serde_json::to_value(schemars::schema_for!(ScaleFactor)).unwrap();
        assert_eq!(scale["minimum"], ScaleFactor::MIN);
        assert_eq!(scale["maximum"], ScaleFactor::MAX);
    }
}
