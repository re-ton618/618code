//! What the current thread took so far: the lines it changed, and how much
//! of the model's context it fills, which a press has told part by part where
//! its agent can ([`super::context`]). A thread nothing was said in has none.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::context;
use crate::model::chrome::{self, NEARLY_USED};
use crate::model::context::can_tell;
use crate::model::{ThreadId, select};
use crate::shell::parts::changed_lines;
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{chrome_cell, hint, progress};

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
    let can_open = store.select(move |model| current.get().is_some_and(|id| can_tell(model, id)));
    let cell = |cell: View, width: f32| {
        cell.w(px(width))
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
    view()
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .child(when(
            move || room.get() && changes.get() != (0, 0),
            move || {
                cell(view(), CHANGES_WIDTH)
                    .tooltip(hint("Lines this thread added and removed"))
                    .child(
                        changed_lines(move || Some(changes.get()), TEXT_SIZE)
                            .flex_col()
                            .gap(px(0.0))
                            .line_height(px(LINE_HEIGHT)),
                    )
            },
        ))
        .child(when(
            move || context.get() > 0.0,
            move || {
                let says = move || {
                    SharedString::from(format!("{}% context", (context.get() * 100.0).round()))
                };
                let filled = move |of: View| {
                    cell(of, CONTEXT_WIDTH)
                        .flex_col()
                        .items_stretch()
                        .gap(px(GAP))
                        .child(line(text(says)).text_color(move || {
                            if nearly.get() {
                                tokens::warning()
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(progress(context, nearly))
                };
                dynamic(move || {
                    if !can_open.get() {
                        return filled(view()).into_element();
                    }
                    let trigger = filled(chrome_cell("Context"));
                    untracked(|| context::opens(current, trigger)).into_element()
                })
            },
        ))
}
