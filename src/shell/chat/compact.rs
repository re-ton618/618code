//! The composer of a thread that works, folded to its line: while it works,
//! a light runs along the bottom of the tab, and nothing else. Pointed at
//! or pressed, it gives way to the whole composer ([`super::composer`]).

use nsh_base::{button, theme};
use nsh_core::animation::sample_easing;
use nsh_core::prelude::*;

use crate::model::{Status, ThreadId, select};
use crate::shell::beat::{STEPS, beat};
use crate::shell::{Here, here};
use crate::theme::CHROME_BORDER_WIDTH;

/// The line's height, its edge included.
pub(super) const HEIGHT: f32 = 32.0 + CHROME_BORDER_WIDTH;
/// The light: its height, and the part of the line it is long.
const LIGHT_HEIGHT: f32 = 2.0;
const LIGHT_SHARE: f32 = 0.22;
/// The line is as many blocks beside each other, and the light goes from one
/// to the next.
const BLOCKS: usize = 60;
/// How often in a step it is looked where the light is.
const LOOKS: usize = 8;

/// The room the folded composer keeps, with the light at its bottom edge.
pub(super) fn compact(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let status = store.select(move |model| select::status(model, thread));
    let runs = computed(move || status.get() == Status::Running);
    button()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(HEIGHT))
        .accessibility_label("Working")
        .on_press(move || store.focus_composer(thread))
        .child(when(runs, light))
}

/// A light that runs along the bottom of the line for as long as it shows.
fn light() -> View {
    let beat = beat();
    view()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(LIGHT_HEIGHT))
        .flex_row()
        .pointer_events(PointerEvents::None)
        .children(lit().iter().map(|block| {
            view()
                .flex_1()
                .h_full()
                .bg(move || theme().primary)
                .bind_opacity(&beat.through(block))
        }))
}

/// How bright each block is in each step: for how much of the step, and how
/// far over the block, the light is on it. So its ends are the softer the
/// faster it goes, and it seems to move where it only goes on and off.
fn lit() -> [[f32; STEPS]; BLOCKS] {
    let way = sample_easing(Easing::EaseInOut, STEPS * LOOKS);
    let mut lit = [[0.0; STEPS]; BLOCKS];
    for (look, along) in way.into_iter().enumerate() {
        let from = (along * (1.0 + LIGHT_SHARE) - LIGHT_SHARE) * BLOCKS as f32;
        let to = from + LIGHT_SHARE * BLOCKS as f32;
        for (n, block) in lit.iter_mut().enumerate() {
            let covered = to.min(n as f32 + 1.0) - from.max(n as f32);
            block[look / LOOKS] += covered.max(0.0) / LOOKS as f32;
        }
    }
    lit
}

/// Text of several lines as one.
pub(super) fn one_line(text: &str) -> SharedString {
    text.split_whitespace().collect::<Vec<_>>().join(" ").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_goes_whole_from_one_end_to_the_other() {
        let lit = lit();
        let long = LIGHT_SHARE * BLOCKS as f32;
        let mut was = -1.0;
        for step in 0..STEPS {
            let bright: f32 = lit.iter().map(|block| block[step]).sum();
            let at = (0..).zip(&lit).map(|(n, block)| n as f32 * block[step]);
            let middle = at.sum::<f32>() / bright;
            // It comes in at one end as the first step begins, and is out of
            // the other as the last one ends.
            assert!(
                bright > 0.0 && middle >= was,
                "{step}: {middle} after {was}"
            );
            if (8..STEPS - 8).contains(&step) {
                assert!((bright - long).abs() < 0.01, "{step}: {bright} of {long}");
            }
            was = middle;
        }
        assert!(lit.iter().flatten().all(|of| (0.0..=1.0).contains(of)));
        assert!(lit.iter().all(|block| block.iter().any(|of| *of > 0.9)));
    }
}
