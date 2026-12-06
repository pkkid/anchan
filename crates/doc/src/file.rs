//! The `.anchan` file: a JSON document with the source image embedded as base64 PNG.
//!
//! ```json
//! {"format":"anchan","version":1,"source":"iVBORw0...","frame":{...},
//!  "crop":{"shot":null,"image":null},"rotation":0,"annotations":[...]}
//! ```
//!
//! Every object refuses unknown fields and every number is range checked, so a hostile file
//! fails with `bad_params` and never panics. [`Document::to_anchan`] writes compact JSON and
//! keeps the embedded PNG bytes exactly as they were read, so a file written by Anchan reads
//! back and writes out again byte for byte. Reading and writing bytes is all this module does;
//! files on disk go through `anchan-fs`.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use anchan_core::{Error, RgbaImage};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::annotation::Annotation;
use crate::document::{Crop, Document, Rotation};
use crate::frame::FrameSettings;

/// The `.anchan` format version this build reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// The largest `.anchan` file this build reads: 1 GiB.
pub const MAX_ANCHAN_BYTES: usize = 1 << 30;

/// An image embedded in a document: its PNG bytes, kept as read, plus the decoded pixels.
///
/// Both halves sit behind `Arc`, so cloning a document (for undo, or a render on another
/// thread) never copies pixels. Two embedded images are equal when their PNG bytes are.
#[derive(Clone)]
pub struct EmbeddedImage {
    png: Arc<[u8]>,
    image: Arc<RgbaImage>,
}

impl EmbeddedImage {
    /// Embeds `image`, encoding it as PNG once.
    pub fn from_image(image: RgbaImage) -> Result<EmbeddedImage, Error> {
        let png = image.to_png()?;
        Ok(EmbeddedImage {
            png: png.into(),
            image: Arc::new(image),
        })
    }

    /// Embeds PNG bytes as they are, after checking they decode.
    pub fn from_png(png: Vec<u8>) -> Result<EmbeddedImage, Error> {
        let image = RgbaImage::from_png(&png)?;
        Ok(EmbeddedImage {
            png: png.into(),
            image: Arc::new(image),
        })
    }

    /// The decoded pixels.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// The PNG bytes.
    pub fn png(&self) -> &[u8] {
        &self.png
    }
}

impl PartialEq for EmbeddedImage {
    fn eq(&self, other: &Self) -> bool {
        self.png == other.png
    }
}

impl fmt::Debug for EmbeddedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "EmbeddedImage({}x{}, {} PNG bytes)",
            self.image.width(),
            self.image.height(),
            self.png.len()
        )
    }
}

impl Serialize for EmbeddedImage {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(&self.png))
    }
}

impl<'de> Deserialize<'de> for EmbeddedImage {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = Cow::<'de, str>::deserialize(d)?;
        let png = STANDARD
            .decode(text.as_bytes())
            .map_err(|e| D::Error::custom(format!("embedded image is not base64: {e}")))?;
        EmbeddedImage::from_png(png).map_err(|e| D::Error::custom(e.message))
    }
}

impl JsonSchema for EmbeddedImage {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("EmbeddedImage")
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "contentEncoding": "base64",
            "contentMediaType": "image/png"
        })
    }
}

/// The only value of the `format` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Format {
    #[serde(rename = "anchan")]
    Anchan,
}

#[derive(Serialize)]
struct FileRef<'a> {
    format: Format,
    version: u32,
    source: &'a EmbeddedImage,
    frame: &'a FrameSettings,
    crop: Crop,
    rotation: Rotation,
    annotations: &'a [Annotation],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileOwned {
    format: Format,
    version: u32,
    source: EmbeddedImage,
    frame: FrameSettings,
    crop: Crop,
    rotation: Rotation,
    annotations: Vec<Annotation>,
}

impl Serialize for Document {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        FileRef {
            format: Format::Anchan,
            version: FORMAT_VERSION,
            source: &self.source,
            frame: &self.frame,
            crop: self.crop,
            rotation: self.rotation,
            annotations: &self.annotations,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let f = FileOwned::deserialize(d)?;
        let Format::Anchan = f.format;
        if f.version != FORMAT_VERSION {
            return Err(D::Error::custom(format!(
                "this is a version {} .anchan file; this build reads version {FORMAT_VERSION}",
                f.version
            )));
        }
        Document::from_parts(f.source, f.frame, f.crop, f.rotation, f.annotations)
            .map_err(|e| D::Error::custom(e.message))
    }
}

impl Document {
    /// The document as `.anchan` JSON bytes (compact).
    ///
    /// Fails with `bad_params` when the file would be over [`MAX_ANCHAN_BYTES`], since
    /// [`Document::from_anchan`] could not read it back.
    pub fn to_anchan(&self) -> Result<Vec<u8>, Error> {
        let bytes = serde_json::to_vec(self)
            .map_err(|e| Error::internal(format!("cannot write .anchan: {e}")))?;
        if bytes.len() > MAX_ANCHAN_BYTES {
            return Err(Error::bad_params(format!(
                "the document is over the {MAX_ANCHAN_BYTES} byte .anchan limit"
            )));
        }
        Ok(bytes)
    }

    /// A document from `.anchan` JSON bytes. Anything malformed, unknown, out of range or over
    /// [`MAX_ANCHAN_BYTES`] fails with `bad_params`.
    pub fn from_anchan(bytes: &[u8]) -> Result<Document, Error> {
        if bytes.len() > MAX_ANCHAN_BYTES {
            return Err(Error::bad_params(format!(
                "an .anchan file is at most {MAX_ANCHAN_BYTES} bytes"
            )));
        }
        serde_json::from_slice(bytes)
            .map_err(|e| Error::bad_params(format!("not a readable .anchan file: {e}")))
    }
}
