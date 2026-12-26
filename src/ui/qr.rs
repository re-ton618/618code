//! A QR code: black on white whatever the theme is, as cameras read it best,
//! each of its modules a whole number of the screen's pixels.
//!
//! It is a picture and no canvas: NSH paints no canvas that is outside its
//! window, and a popup can be there, on a screen that has no other room for it.

use nsh_core::element::{ImageSrc, pixel_ratio};
use nsh_core::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};

/// What is left white around it, in modules: less is not read everywhere.
const QUIET: i32 = 4;

/// The code of `text`, on a white square `side` wide. `label` tells what it is
/// to who cannot see it.
pub(crate) fn qr(label: &'static str, text: &str, side: f32) -> View {
    // As short as it gets, for modules as large as they get: a screen has no
    // dirt on it. One too long for any code, some 3,000 letters, is none.
    let code = QrCode::encode_text(text, QrCodeEcc::Low).ok();
    let picture = code.map(|code| {
        image(move || {
            let ratio = pixel_ratio();
            let across = (side * ratio) as u32;
            // As large as its pixels are, or it would be drawn soft.
            let points = px(across as f32 / ratio);
            ImageSrc::rgba(across, across, pixels(&code, across)).size(size(points, points))
        })
    });
    view()
        .w(px(side))
        .h(px(side))
        .flex_shrink_0()
        .bg(white())
        .role(AccessibilityRole::Image)
        .label(label)
        .children(picture)
}

/// The code in the middle of a white square of `across` pixels, as RGBA.
fn pixels(code: &QrCode, across: u32) -> Vec<u8> {
    let across = across as i32;
    let module = (across / (code.size() + 2 * QUIET)).max(1);
    let start = (across - code.size() * module) / 2;
    let module_at = |pixel: i32| (pixel - start).div_euclid(module);
    let mut pixels = Vec::with_capacity((across * across * 4) as usize);
    for y in 0..across {
        for x in 0..across {
            // White outside the code, too.
            let black = code.get_module(module_at(x), module_at(y));
            let shade = if black { 0 } else { u8::MAX };
            pixels.extend([shade, shade, shade, u8::MAX]);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a-phone" as `qrencode` makes it: another program than draws it here.
    const CODE: [&str; 21] = [
        "#######..####.#######",
        "#.....#...#.#.#.....#",
        "#.###.#.#.###.#.###.#",
        "#.###.#.##.#..#.###.#",
        "#.###.#..#.##.#.###.#",
        "#.....#..#.#..#.....#",
        "#######.#.#.#.#######",
        "...........#.........",
        "...##.##.##......##..",
        "..####.#......#.##...",
        "..##.##.#.#.##.#..#.#",
        ".###.....#..#..##.##.",
        "...#..#..#.####.#..##",
        "........##...##.#.##.",
        "#######.######..#.#..",
        "#.....#...##.....###.",
        "#.###.#.#...#.#.##.##",
        "#.###.#.#.##..#..#...",
        "#.###.#..###....#####",
        "#.....#....#.########",
        "#######.....#.#......",
    ];

    #[test]
    fn what_is_drawn_is_the_code_on_whole_pixels_with_white_around() {
        let code = QrCode::encode_text("a-phone", QrCodeEcc::Low).unwrap();
        for (across, module) in [(220, 7), (275, 9), (330, 11), (440, 15)] {
            let drawn = pixels(&code, across);
            let across = across as usize;
            assert_eq!(drawn.len(), across * across * 4);
            let start = (across - CODE.len() * module) / 2;
            assert!(start >= 4 * module);
            for (at, pixel) in drawn.chunks(4).enumerate() {
                let (x, y) = (at % across, at / across);
                let of = |at: usize| at.checked_sub(start).map(|at| at / module);
                let row = of(y).and_then(|y| CODE.get(y));
                let cell = of(x).and_then(|x| row?.as_bytes().get(x));
                let shade = if cell == Some(&b'#') { 0 } else { 255 };
                assert_eq!(pixel, [shade, shade, shade, 255], "{x}, {y} of {across}");
            }
        }
    }
}
