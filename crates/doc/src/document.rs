//! [`Document`]: the source image, frame settings, crop, rotation and ordered annotations.
//!
//! Fields are private and every change goes through [`Document::apply`] (see `ops`), so a
//! document that exists always satisfies its invariants: annotation ids are unique, there are
//! at most [`MAX_ANNOTATIONS`], and the shot crop lies inside the source image.

use std::borrow::Cow;

use anchan_core::geometry::PixelRect;
use anchan_core::{AnnotationId, Error, RgbaImage, ValueError};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::annotation::{Annotation, Shape};
use crate::file::EmbeddedImage;
use crate::frame::FrameSettings;

/// The most annotations one document may hold.
pub const MAX_ANNOTATIONS: usize = 10_000;

/// The largest width, height or origin of an export crop, in pixels.
pub const MAX_EXPORT_CROP: u32 = 1 << 20;

/// A Snap document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub(crate) source: EmbeddedImage,
    pub(crate) frame: FrameSettings,
    pub(crate) crop: Crop,
    pub(crate) rotation: Rotation,
    pub(crate) annotations: Vec<Annotation>,
}

/// Which crop a crop operation sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CropTarget {
    /// The screenshot inside the frame, in source-image pixels.
    Shot,
    /// The whole framed export, in export pixels at 1x.
    Image,
}

/// The document's two crops. `None` means uncropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    /// Crop of the screenshot, in source-image pixels, inside the source image.
    pub shot: Option<PixelRect>,
    /// Crop of the framed export, in export pixels at 1x.
    pub image: Option<PixelRect>,
}

impl Crop {
    /// The crop for `target`.
    pub fn get(&self, target: CropTarget) -> Option<PixelRect> {
        match target {
            CropTarget::Shot => self.shot,
            CropTarget::Image => self.image,
        }
    }

    pub(crate) fn slot(&mut self, target: CropTarget) -> &mut Option<PixelRect> {
        match target {
            CropTarget::Shot => &mut self.shot,
            CropTarget::Image => &mut self.image,
        }
    }
}

/// Clockwise rotation of the screenshot in quarter turns, `0..=3`. Serialized as that number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Rotation(u8);

impl Rotation {
    /// No rotation.
    pub const NONE: Rotation = Rotation(0);

    /// A rotation of `quarter_turns` clockwise; any integer, taken modulo 4.
    pub fn from_quarter_turns(quarter_turns: i32) -> Rotation {
        // rem_euclid(4) is in 0..4, so the cast cannot truncate.
        Rotation(quarter_turns.rem_euclid(4) as u8)
    }

    /// Quarter turns clockwise, `0..=3`.
    pub fn quarter_turns(self) -> u8 {
        self.0
    }

    /// Clockwise degrees: 0, 90, 180 or 270.
    pub fn degrees(self) -> u16 {
        u16::from(self.0) * 90
    }
}

impl TryFrom<u8> for Rotation {
    type Error = ValueError;
    fn try_from(v: u8) -> Result<Self, ValueError> {
        if v < 4 {
            Ok(Rotation(v))
        } else {
            Err(ValueError::OutOfRange)
        }
    }
}

impl From<Rotation> for u8 {
    fn from(v: Rotation) -> u8 {
        v.0
    }
}

impl JsonSchema for Rotation {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Rotation")
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": 0, "maximum": 3 })
    }
}

impl Document {
    /// A new document around `image`, with no frame, crop, rotation or annotations.
    pub fn new(image: RgbaImage) -> Result<Document, Error> {
        Ok(Document::from_source(EmbeddedImage::from_image(image)?))
    }

    /// A new document around an already embedded image.
    pub fn from_source(source: EmbeddedImage) -> Document {
        Document {
            source,
            frame: FrameSettings::default(),
            crop: Crop::default(),
            rotation: Rotation::NONE,
            annotations: Vec::new(),
        }
    }

    /// A document from its parts, checking every invariant. Used when loading a file.
    pub fn from_parts(
        source: EmbeddedImage,
        frame: FrameSettings,
        crop: Crop,
        rotation: Rotation,
        annotations: Vec<Annotation>,
    ) -> Result<Document, Error> {
        if annotations.len() > MAX_ANNOTATIONS {
            return Err(Error::bad_params(format!(
                "a document holds at most {MAX_ANNOTATIONS} annotations"
            )));
        }
        let mut ids: Vec<AnnotationId> = annotations.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::bad_params("annotation ids must be unique"));
        }
        let doc = Document {
            source,
            frame,
            crop: Crop::default(),
            rotation,
            annotations,
        };
        doc.check_crop(CropTarget::Shot, crop.shot)?;
        doc.check_crop(CropTarget::Image, crop.image)?;
        Ok(Document { crop, ..doc })
    }

    /// The source image.
    pub fn source(&self) -> &EmbeddedImage {
        &self.source
    }

    /// The frame settings.
    pub fn frame(&self) -> &FrameSettings {
        &self.frame
    }

    /// The crops.
    pub fn crop(&self) -> Crop {
        self.crop
    }

    /// The rotation.
    pub fn rotation(&self) -> Rotation {
        self.rotation
    }

    /// The annotations, bottom to top.
    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    /// The annotation with `id`.
    pub fn annotation(&self, id: AnnotationId) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    /// The position of `id`, bottom to top.
    pub fn index_of(&self, id: AnnotationId) -> Option<usize> {
        self.annotations.iter().position(|a| a.id == id)
    }

    /// An id no annotation uses: one past the largest, or `None` once ids run out.
    pub fn next_annotation_id(&self) -> Option<AnnotationId> {
        match self.annotations.iter().map(|a| a.id).max() {
            None => Some(AnnotationId::FIRST),
            Some(max) => max.next(),
        }
    }

    /// The number shown on a number badge: its 1-based position among the document's
    /// number badges, bottom to top. `None` when `id` is not a number badge.
    pub fn number_of(&self, id: AnnotationId) -> Option<usize> {
        let mut n = 0;
        for a in &self.annotations {
            if matches!(a.shape, Shape::Number { .. }) {
                n += 1;
                if a.id == id {
                    return Some(n);
                }
            }
        }
        None
    }

    /// Checks a crop for `target` against this document.
    pub(crate) fn check_crop(
        &self,
        target: CropTarget,
        rect: Option<PixelRect>,
    ) -> Result<(), Error> {
        let Some(r) = rect else {
            return Ok(());
        };
        if r.width == 0 || r.height == 0 || r.x < 0 || r.y < 0 {
            return Err(Error::bad_params(
                "a crop needs a non-negative origin and a non-zero size",
            ));
        }
        let (x, y) = (u64::from(r.x.unsigned_abs()), u64::from(r.y.unsigned_abs()));
        let (right, bottom) = (x + u64::from(r.width), y + u64::from(r.height));
        let (max_w, max_h) = match target {
            CropTarget::Shot => {
                let img = self.source.image();
                (u64::from(img.width()), u64::from(img.height()))
            }
            CropTarget::Image => (u64::from(MAX_EXPORT_CROP), u64::from(MAX_EXPORT_CROP)),
        };
        if right > max_w || bottom > max_h {
            return Err(Error::bad_params(match target {
                CropTarget::Shot => "the screenshot crop must lie inside the image".to_owned(),
                CropTarget::Image => {
                    format!("the export crop must lie within {MAX_EXPORT_CROP} px")
                }
            }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::Color;

    fn doc() -> Document {
        Document::new(RgbaImage::filled(4, 3, Color::WHITE).unwrap()).unwrap()
    }

    #[test]
    fn rotation_wraps_any_integer() {
        assert_eq!(Rotation::from_quarter_turns(-1).quarter_turns(), 3);
        assert_eq!(Rotation::from_quarter_turns(i32::MIN).quarter_turns(), 0);
        assert_eq!(Rotation::from_quarter_turns(5).degrees(), 90);
        assert!(serde_json::from_str::<Rotation>("4").is_err());
        assert!(serde_json::from_str::<Rotation>("-1").is_err());
    }

    #[test]
    fn crops_are_checked_against_the_image() {
        let d = doc();
        let rect = |x, y, width, height| {
            Some(PixelRect {
                x,
                y,
                width,
                height,
            })
        };
        assert!(d.check_crop(CropTarget::Shot, rect(0, 0, 4, 3)).is_ok());
        assert!(d.check_crop(CropTarget::Shot, rect(1, 0, 4, 3)).is_err());
        assert!(d.check_crop(CropTarget::Shot, rect(-1, 0, 1, 1)).is_err());
        assert!(d.check_crop(CropTarget::Shot, rect(0, 0, 0, 1)).is_err());
        assert!(
            d.check_crop(CropTarget::Image, rect(0, 0, 100, 100))
                .is_ok()
        );
        assert!(
            d.check_crop(CropTarget::Image, rect(i32::MAX, 0, u32::MAX, 1))
                .is_err()
        );
        assert!(d.check_crop(CropTarget::Shot, None).is_ok());
    }

    #[test]
    fn ids_start_at_one() {
        assert_eq!(doc().next_annotation_id(), Some(AnnotationId::FIRST));
    }
}
