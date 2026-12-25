//! The pastes that are folded in a composer's field, cells of the strip of
//! what goes with the message. Each has the mark that stands for it in the
//! text ([`crate::model::pasted`]), and is opened there or taken out.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::strips::{STRIP_GAP, padding_x, remove_icon_size, strip_height, strip_text_size};
use crate::model::field::Message as FieldMessage;
use crate::model::{Message, Model, ThreadId};
use crate::shell::{Here, here};
use crate::ui::{Icon, Tone, chrome_button, hint};

/// How much of a paste its tooltip tells.
const MOST_HINTED: usize = 120;
/// A mark is taller than the letters around it.
const MARK_HEIGHT: f32 = 18.0;

/// What a cell tells of a paste.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Folded {
    mark: char,
    label: SharedString,
    begins: SharedString,
}

/// Those in the thread's draft, in the order of its text.
pub(super) fn folded(model: &Model, thread: ThreadId) -> Vec<Folded> {
    let Some(desk) = model.desk(thread) else {
        return Vec::new();
    };
    let folded = desk.draft.folded().into_iter().map(|paste| Folded {
        mark: paste.mark,
        label: paste.label.clone(),
        begins: paste.begins(MOST_HINTED),
    });
    folded.collect()
}

pub(super) fn cells(thread: ThreadId, folded: Memo<Vec<Folded>>) -> impl IntoElement {
    let Here { store, .. } = here();
    let cell = move |paste: ReadSignal<Folded>, _: ReadSignal<usize>| {
        let mark = paste.with_untracked(|paste| paste.mark);
        let tell = move |message: fn(ThreadId, char) -> FieldMessage| {
            move || store.dispatch(Message::Field(message(thread, mark)))
        };
        let press = |icon, label, tone, message| {
            chrome_button(icon, remove_icon_size(), label, tone, tell(message))
                .w(px(strip_height()))
        };
        view()
            .h_full()
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .gap(px(STRIP_GAP))
            .pl(px(padding_x()))
            .border_r_1()
            .border_color(move || theme().border)
            .child(
                text(mark.to_string())
                    .text_size(px(strip_text_size()))
                    .line_height(px(MARK_HEIGHT))
                    .text_color(move || theme().primary),
            )
            .child(
                text(move || paste.get().label)
                    .text_size(px(strip_text_size()))
                    .number_of_lines(1)
                    .text_color(move || theme().foreground)
                    .tooltip(hint(move || paste.get().begins)),
            )
            .child(
                view()
                    .h_full()
                    .flex_row()
                    .child(press(
                        Icon::ChevronDown,
                        "Open pasted text",
                        Tone::Quiet,
                        FieldMessage::Opened,
                    ))
                    .child(press(
                        Icon::Close,
                        "Remove pasted text",
                        Tone::Danger,
                        FieldMessage::Removed,
                    )),
            )
    };
    each(folded, |paste: &Folded| paste.mark, cell)
}
