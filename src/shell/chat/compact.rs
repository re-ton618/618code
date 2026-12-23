//! The composer of a thread that works, folded to its line: while it works,
//! a light runs along the bottom of the tab, and nothing else. Pointed at
//! or pressed, it gives way to the whole composer ([`super::composer`]).

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::model::{Status, ThreadId, select};
use crate::shell::{Here, here};
use crate::theme::CHROME_BORDER_WIDTH;

/// The line's height, its edge included.
pub(super) const HEIGHT: f32 = 32.0 + CHROME_BORDER_WIDTH;
/// The light: its height, the part of the line it is long, and how long it
/// takes from one end to the other. It needs no more frames than that.
const LIGHT_HEIGHT: f32 = 2.0;
const LIGHT_SHARE: f32 = 0.22;
const LIGHT_MS: f32 = 1_800.0;
const LIGHT_RATE: f32 = 60.0;

/// The room the folded composer keeps, `width` wide, with the light at its
/// bottom edge.
pub(super) fn compact(thread: ThreadId, width: ReadSignal<f32>) -> impl IntoElement {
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
        .child(when(runs, move || light(width)))
}

/// A light that runs along the bottom of the line for as long as it shows.
fn light(width: ReadSignal<f32>) -> View {
    let along = animated_value(0.0);
    along.keyframes(
        [Keyframe::new(0.0), Keyframe::new(1.0)],
        KeyframeTiming::new(LIGHT_MS)
            .easing(Easing::EaseInOut)
            .infinite()
            .frame_rate(LIGHT_RATE),
    );
    view()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(LIGHT_HEIGHT))
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        // Made anew as the tab gets another width.
        .child(dynamic(move || {
            let (whole, long) = (width.get(), width.get() * LIGHT_SHARE);
            let at = along.interpolate(&[0.0, 1.0], &[-long, whole]);
            view()
                .w(px(long))
                .h_full()
                .bg(move || theme().primary)
                .bind_translate_x(&at)
        }))
}

/// Text of several lines as one.
pub(super) fn one_line(text: &str) -> SharedString {
    text.split_whitespace().collect::<Vec<_>>().join(" ").into()
}
