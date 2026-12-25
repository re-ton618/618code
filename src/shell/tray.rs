//! The app's icon in the system's tray: the way back in while no window is
//! open, and there while one is, as it tells whether something waits for the
//! user. A desktop without a tray shows nothing; starting the app again
//! opens its window too.

use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::{MenuItem, set_tray, tray as icon};
use nsh_core::prelude::*;

use crate::TITLE;
use crate::model::Message;
use crate::model::background::Message as BackgroundMessage;
use crate::model::select::{self, Counts};
use crate::store::Store;
use crate::theme as tokens;

/// The mark: a prompt, of rectangles as all the app is. Each is left, top,
/// width and height on a grid this wide and high.
const GRID: u32 = 24;
const PROMPT: [[u32; 4]; 6] = [
    [3, 4, 5, 3],
    [6, 7, 5, 3],
    [9, 10, 5, 3],
    [6, 13, 5, 3],
    [3, 16, 5, 3],
    [13, 18, 8, 3],
];
/// With something that waits for the user it has this too.
const WAITS: [u32; 4] = [16, 2, 6, 6];
/// How many pixels a step of the grid is in the picture, which the system
/// makes smaller: 16, 24 and 32 all go into the whole.
const STEP: u32 = 4;

/// Shows the icon for as long as the caller's owner lives.
pub(crate) fn tray(store: Store) {
    let counts = store.select(select::counts);
    let send = move |message: BackgroundMessage| {
        move || store.dispatch(Message::Background(message.clone()))
    };
    effect(move || {
        let counts = counts.get();
        let picture = if counts.waiting > 0 {
            waits(color(tokens::warning()))
        } else {
            rests()
        };
        set_tray(
            icon()
                .icon(picture)
                .tooltip(says(counts))
                .menu([
                    MenuItem::new("Open").on_select(send(BackgroundMessage::Opening)),
                    MenuItem::new("New thread").on_select(send(BackgroundMessage::NewThread)),
                    MenuItem::separator(),
                    MenuItem::new("Quit").on_select(send(BackgroundMessage::Quitting(None))),
                ])
                .on_click(move |_| send(BackgroundMessage::Opening)()),
        );
    });
}

/// What it says as the pointer rests on it.
fn says(Counts { running, waiting }: Counts) -> String {
    let waits = match waiting {
        0 => None,
        1 => Some("1 needs you".to_owned()),
        waiting => Some(format!("{waiting} need you")),
    };
    let runs = (running > 0).then(|| format!("{running} running"));
    let parts: Vec<_> = [Some(TITLE.to_owned()), waits, runs]
        .into_iter()
        .flatten()
        .collect();
    parts.join(" \u{b7} ")
}

/// The mark alone. The system paints what is drawn in lines itself, to be
/// seen on its panel.
fn rests() -> ImageSrc {
    let path: String = PROMPT
        .iter()
        .map(|[left, top, width, height]| format!("M{left} {top}h{width}v{height}h-{width}z"))
        .collect();
    ImageSrc::svg_markup(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {GRID} {GRID}"><path d="{path}"/></svg>"#
    ))
}

/// The mark as something waits for the user, all in `color`: a picture, as
/// only those keep theirs.
fn waits(color: Hsla) -> ImageSrc {
    let Rgba { r, g, b, .. } = color.to_rgb();
    let [r, g, b] = [r, g, b].map(|part| (part * 255.0).round() as u8);
    let side = GRID * STEP;
    let mut pixels = vec![0; (side * side * 4) as usize];
    for [left, top, width, height] in PROMPT.iter().chain([&WAITS]) {
        for y in top * STEP..(top + height) * STEP {
            let row = ((y * side + left * STEP) * 4) as usize;
            let row = &mut pixels[row..][..(width * STEP * 4) as usize];
            row.as_chunks_mut::<4>().0.fill([r, g, b, u8::MAX]);
        }
    }
    ImageSrc::rgba(side, side, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_waits_first_and_nothing_of_what_rests() {
        let of = |running, waiting| says(Counts { running, waiting });
        assert_eq!(of(0, 0), "618code");
        assert_eq!(of(3, 1), "618code \u{b7} 1 needs you \u{b7} 3 running");
        assert_eq!(of(0, 2), "618code \u{b7} 2 need you");
    }
}
