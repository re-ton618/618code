//! A QR code: black on white whatever the theme is, as cameras read it best,
//! each of its modules a whole number of the screen's pixels.

use nsh_core::element::pixel_ratio;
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
    let drawing = canvas(move || {
        let ratio = pixel_ratio();
        code.as_ref()
            .map_or_else(Painter::new, |code| draw(code, side, ratio))
    });
    view()
        .w(px(side))
        .h(px(side))
        .flex_shrink_0()
        .bg(white())
        .role(AccessibilityRole::Image)
        .label(label)
        .child(drawing.w_full().h_full())
}

/// Draws the code in the middle of a square `side` points wide, of which each
/// has `ratio` pixels. What is black beside one another in a row is one
/// rectangle, and all begin and end where a pixel does: no line shows between.
fn draw(code: &QrCode, side: f32, ratio: f32) -> Painter {
    let size = code.size();
    let across = (side * ratio).floor() as i32;
    let module = (across / (size + 2 * QUIET)).max(1);
    let start = (across - size * module) / 2;
    let at = |modules: i32| (start + modules * module) as f32 / ratio;
    let tall = module as f32 / ratio;
    let mut painter = Painter::new().fill_color(black());
    for y in 0..size {
        let mut x = 0;
        while x < size {
            let from = x;
            while x < size && code.get_module(x, y) {
                x += 1;
            }
            if x > from {
                painter = painter.fill_rect(at(from), at(y), at(x) - at(from), tall);
            }
            x += 1;
        }
    }
    painter
}

#[cfg(test)]
mod tests {
    use nsh_core::canvas::{CanvasOp, Num};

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

    /// The pixels of the square that are black, by what was drawn.
    fn pixels(drawn: Painter, side: f32, ratio: f32) -> Vec<Vec<bool>> {
        let across = (side * ratio) as usize;
        let mut pixels = vec![vec![false; across]; across];
        for op in drawn.finish().ops {
            let CanvasOp::FillRect(rect) = op else {
                continue;
            };
            let [x, y, wide, tall] = rect.map(|of| {
                let Num::Const(points) = of else {
                    panic!("it does not move");
                };
                let pixels = points * ratio;
                let whole = pixels.round();
                assert!((pixels - whole).abs() < 0.01, "{pixels} at {ratio}");
                whole as usize
            });
            for row in &mut pixels[y..y + tall] {
                for pixel in &mut row[x..x + wide] {
                    assert!(!*pixel, "it is drawn once");
                    *pixel = true;
                }
            }
        }
        pixels
    }

    #[test]
    fn what_is_drawn_is_the_code_on_whole_pixels_with_white_around() {
        let code = QrCode::encode_text("a-phone", QrCodeEcc::Low).unwrap();
        for (ratio, module) in [(1.0, 7), (1.25, 9), (1.5, 11), (2.0, 15)] {
            let pixels = pixels(draw(&code, 220.0, ratio), 220.0, ratio);
            let start = pixels.iter().position(|row| row.contains(&true)).unwrap();
            assert!(start >= 4 * module);
            for (y, row) in pixels.iter().enumerate() {
                for (x, black) in row.iter().enumerate() {
                    let of = |at: usize| at.checked_sub(start).map(|at| at / module);
                    let row = of(y).and_then(|y| CODE.get(y));
                    let cell = of(x).and_then(|x| row?.as_bytes().get(x));
                    assert_eq!(*black, cell == Some(&b'#'), "{x}, {y} at {ratio}");
                }
            }
        }
    }
}
