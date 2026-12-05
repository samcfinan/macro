//! Pictures from image bytes. Every image is decoded under limits and
//! re-encoded as PNG, the only format docx-rs writes; anything that fails
//! stays as alt text, since `Pic::new` panics on bytes it cannot read.

use docx_rs::Pic;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::io::Cursor;

/// The most PNG bytes one document embeds. Images past it stay as alt text.
pub const MAX_EMBEDDED_BYTES: usize = 64 * 1024 * 1024;

/// The longest side an image is decoded at, in pixels.
const MAX_DECODED_SIDE: u32 = 10_000;

/// The most memory one decode may allocate.
const MAX_DECODE_ALLOC: u64 = 256 * 1024 * 1024;

/// The longest side an embedded image keeps, in pixels: about 270 dpi across
/// the text width, so larger images are scaled down before encoding.
const MAX_EMBEDDED_SIDE: u32 = 1_600;

const EMU_PER_PIXEL: u64 = 9_525;
const EMU_PER_TWIP: u64 = 635;

/// A picture no wider than `text_width` twips and its PNG size, or `None` for
/// bytes that are not a supported image or whose PNG exceeds `budget`.
pub fn picture(bytes: &[u8], text_width: usize, budget: usize) -> Option<(Pic, usize)> {
    let decoded = decode(bytes)?;
    let decoded = if decoded.width().max(decoded.height()) > MAX_EMBEDDED_SIDE {
        decoded.thumbnail(MAX_EMBEDDED_SIDE, MAX_EMBEDDED_SIDE)
    } else {
        decoded
    };

    let (width, height) = (decoded.width(), decoded.height());
    let mut png = Cursor::new(Vec::new());
    decoded.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let png = png.into_inner();
    let size = png.len();
    if size > budget {
        return None;
    }

    // Shown at its pixel size at 96 dpi, scaled down to fit the text width.
    let full = u64::from(width) * EMU_PER_PIXEL;
    let shown = full.min(text_width as u64 * EMU_PER_TWIP);
    let tall = u64::from(height) * EMU_PER_PIXEL * shown / full.max(1);
    let picture = Pic::new_with_dimensions(png, width, height)
        .size(u32::try_from(shown).ok()?, u32::try_from(tall).ok()?);
    Some((picture, size))
}

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODED_SIDE);
    limits.max_image_height = Some(MAX_DECODED_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits.clone());
    // Photos store their rotation as EXIF, which the PNG re-encode drops:
    // turn the pixels instead.
    let mut decoder = reader.into_decoder().ok()?;
    // `into_decoder` checks dimensions only; refuse a pixel buffer past the
    // allocation limit before decoding, as `ImageReader::decode` does.
    limits.reserve(decoder.total_bytes()).ok()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = DynamicImage::from_decoder(decoder).ok()?;
    decoded.apply_orientation(orientation);
    Some(decoded)
}
