//! A picture made small enough to be sent to a phone.

use std::io::{Cursor, Read, Seek};
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage, RgbaImage};

use super::{MOST_BYTES, TOO_LARGE, UNREADABLE, open, size, why};

const QUALITY: u8 = 80;
/// How much smaller each side gets where the bytes are too many: by what they
/// tell, but no less and no more than this.
const STEPS: (f64, f64) = (0.3, 0.9);

/// The picture at `path` with no side longer than `most_px`, in no more than
/// `most_bytes`: the file's own bytes where they fit, and else a JPEG or a
/// PNG, whichever is less. One that lets through what is behind it stays a PNG
/// while there is room for that, and is on white then. Of one that moves it is
/// the first picture. It takes a moment: not for the UI's thread.
pub(crate) fn small(path: &Path, most_px: u32, most_bytes: usize) -> Result<Vec<u8>, String> {
    let (mut reads, format) = open(path)?;
    let mut bytes = Vec::new();
    reads
        .rewind()
        .and_then(|()| reads.take(MOST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| why(&error))?;
    // It may have grown since it was opened.
    if bytes.len() as u64 > MOST_BYTES {
        return Err(TOO_LARGE.to_owned());
    }
    let (width, height) = size(Cursor::new(&bytes), format)?;
    let mut decoder = ImageReader::with_format(Cursor::new(&bytes), format)
        .into_decoder()
        .map_err(|_| UNREADABLE)?;
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    // Not everything that shows pictures turns one as the camera was held.
    let is_upright = held == Orientation::NoTransforms;
    if is_upright && width.max(height) <= most_px && bytes.len() <= most_bytes {
        drop(decoder);
        return Ok(bytes);
    }
    let picture = DynamicImage::from_decoder(decoder).map_err(|_| UNREADABLE)?;
    let mut picture = if picture.color().has_alpha() {
        DynamicImage::ImageRgba8(picture.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(picture.into_rgb8())
    };
    let mut side = width.max(height).min(most_px).max(1);
    if side < width.max(height) {
        picture = picture.resize(side, side, FilterType::Triangle);
    }
    picture.apply_orientation(held);
    loop {
        let bytes = encoded(&picture, most_bytes)?;
        if bytes.len() <= most_bytes {
            return Ok(bytes);
        }
        if side == 1 {
            return Err("picture cannot be made that small".to_owned());
        }
        let share = (most_bytes as f64 / bytes.len() as f64).sqrt();
        side = ((f64::from(side) * share.clamp(STEPS.0, STEPS.1)) as u32).max(1);
        picture = picture.resize(side, side, FilterType::Triangle);
    }
}

/// The picture as a file, the better one for `most` bytes.
fn encoded(picture: &DynamicImage, most: usize) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|_| UNREADABLE)?;
    let rgba = picture.as_rgba8();
    let seen_through = |of: &RgbaImage| of.pixels().any(|pixel| pixel.0[3] < u8::MAX);
    if png.len() <= most && rgba.is_some_and(seen_through) {
        return Ok(png);
    }
    let on_white = rgba.map(on_white);
    let flat = on_white.as_ref().or(picture.as_rgb8()).ok_or(UNREADABLE)?;
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode_image(flat)
        .map_err(|_| UNREADABLE)?;
    Ok(if png.len() < jpeg.len() { png } else { jpeg })
}

fn on_white(picture: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [colors @ .., alpha] = picture.get_pixel(x, y).0;
        let white = u16::from(u8::MAX - alpha) * 255;
        Rgb(colors.map(|color| ((u16::from(color) * u16::from(alpha) + white) / 255) as u8))
    })
}
