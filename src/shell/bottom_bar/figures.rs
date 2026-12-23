//! What the current thread took so far: the lines it changed, and how much
//! of the model's context it fills. A thread nothing was said in has none.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::chrome::{self, NEARLY_USED};
use crate::model::{ThreadId, select};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{hint, progress};

const PADDING: f32 = 10.0;
const GAP: f32 = 6.0;
const TEXT_SIZE: f32 = 11.0;
const LINE_HEIGHT: f32 = 14.0;
/// Fits "+9999", and "100% context".
const CHANGES_WIDTH: f32 = 58.0;
const CONTEXT_WIDTH: f32 = 96.0;

/// Both cells, the changes only while there is `room` for them.
pub(super) fn figures(current: Memo<Option<ThreadId>>, room: Memo<bool>) -> View {
    let Here { store, .. } = here();
    let changes = store.select(move |model| {
        let changes = current.get().map(|id| chrome::changes(model, id));
        changes.unwrap_or_default()
    });
    // In whole percents, as it is told: it grows with every word.
    let context = store.select(move |model| {
        let share = current
            .get()
            .and_then(|id| select::context_share(model, id));
        (share.unwrap_or(0.0) * 100.0).round() / 100.0
    });
    let nearly = computed(move || context.get() >= NEARLY_USED);
    let cell = |width: f32| {
        view()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .justify_center()
            .px(px(PADDING))
            .border_l_1()
            .border_color(move || theme().border)
    };
    let line = |says: Text| {
        says.text_size(px(TEXT_SIZE))
            .line_height(px(LINE_HEIGHT))
            .number_of_lines(1)
            .tabular_nums()
    };
    let count = move |sign: char, of: fn((u32, u32)) -> u32| {
        line(text(move || {
            SharedString::from(format!("{sign}{}", of(changes.get())))
        }))
    };
    view()
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .child(when(
            move || room.get() && changes.get() != (0, 0),
            move || {
                cell(CHANGES_WIDTH)
                    .tooltip(hint("Lines this thread added and removed"))
                    .child(count('+', |(added, _)| added).text_color(tokens::success))
                    .child(
                        count('\u{2212}', |(_, removed)| removed)
                            .text_color(move || theme().destructive),
                    )
            },
        ))
        .child(when(
            move || context.get() > 0.0,
            move || {
                let says = move || {
                    SharedString::from(format!("{}% context", (context.get() * 100.0).round()))
                };
                cell(CONTEXT_WIDTH)
                    .gap(px(GAP))
                    .child(line(text(says)).text_color(move || {
                        if nearly.get() {
                            tokens::warning()
                        } else {
                            theme().muted_foreground
                        }
                    }))
                    .child(progress(context, nearly))
            },
        ))
}
