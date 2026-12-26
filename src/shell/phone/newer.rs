//! A newer version of the app, in a strip under the bar of the list and of the
//! page that pairs: a phone that is too old for its computer has to get it too.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::rows::note;
use super::{CELL_HEIGHT, PADDING, SMALL_SIZE};
use crate::model::updates::{self, Answer};
use crate::shell::{Here, here, release};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{Icon, Tone, chrome_button, pressable};

const GAP: f32 = 10.0;
const ICON_SIZE: f32 = 16.0;

/// It is there until the user has it or does not want it. A press has the
/// phone's system ask about it.
pub(super) fn newer() -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let there = store.select(|model| updates::told(model).is_some());
    let waits = store.select(|model| updates::answers(model).contains(&Answer::Get));
    let says = store.select(release::says);
    let row = move || {
        view()
            .w_full()
            .h(px(CELL_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .flex_row()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                pressable!(button().flex_1().min_w(px(0.0)).h_full(), background)
                    .flex_row()
                    .items_center()
                    .gap(px(GAP))
                    .px(px(PADDING))
                    .accessibility_label(move || says.get())
                    .on_press(move || release::answer(here, Answer::Get))
                    .child(
                        Icon::Update
                            .view(ICON_SIZE)
                            .text_color(move || theme().primary),
                    )
                    .child(
                        text(move || says.get())
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(SMALL_SIZE))
                            .number_of_lines(1)
                            .text_color(move || theme().primary),
                    ),
            )
            .child(
                chrome_button(
                    Icon::Close,
                    ICON_SIZE,
                    "Ignore this version",
                    Tone::Quiet,
                    move || release::answer(here, Answer::Ignore),
                )
                .w(px(CELL_HEIGHT))
                .border_l_1()
                .border_color(move || theme().border),
            )
    };
    when(there, move || {
        when(waits, row).otherwise(move || note(move || says.get()).bg(move || theme().card))
    })
}
