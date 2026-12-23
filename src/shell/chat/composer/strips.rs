//! The strips over a composer's field: the messages that wait, and the
//! files that go with the one being written.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::format;
use crate::model::thread::{Draft, Queued};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::shell::chat::compact::one_line;
use crate::shell::parts::BAR_CELL_WIDTH;
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, caption, chrome_button, hint};

pub(super) const PADDING_X: f32 = 10.0;
pub(super) const STRIP_HEIGHT: f32 = 28.0;
pub(super) const STRIP_TEXT_SIZE: f32 = 11.0;
pub(super) const STRIP_GAP: f32 = 8.0;
const TAG_SIZE: f32 = 9.0;
/// "NEXT" and "THEN" take the same room, with what is around them.
const TAG_WIDTH: f32 = 46.0;
const TAG_SPACING: f32 = 0.8;
pub(super) const REMOVE_ICON_SIZE: f32 = 10.0;
/// The most messages that show waiting; the rest scroll.
const MOST_QUEUED: f32 = 4.0;
const FILE_WIDTH: f32 = 180.0;

/// The messages that wait for the turn to end, the next one first.
pub(super) fn queue(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let waiting = store.select(move |model| {
        model
            .threads
            .get(&thread)
            .map(|thread| {
                let row = |queued: &Queued| (queued.id, says(&queued.draft));
                thread.queue.iter().map(row).collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let some = computed(move || waiting.with(|waiting| !waiting.is_empty()));
    let row = move |queued: ReadSignal<(u32, SharedString)>, at: ReadSignal<usize>| {
        let unqueue = move || {
            let (id, _) = queued.get_untracked();
            store.dispatch(Message::Threads(ThreadMessage::Unqueued(thread, id)));
        };
        let tag = move || if at.get() == 0 { "NEXT" } else { "THEN" };
        view()
            .w_full()
            .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                caption(tag, TAG_SIZE)
                    .letter_spacing(AbsoluteLength::from(px(TAG_SPACING)))
                    .flex_shrink_0()
                    .w(px(TAG_WIDTH))
                    .pl(px(PADDING_X))
                    .text_color(tokens::text_faint),
            )
            .child(
                text(move || queued.get().1)
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(STRIP_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground)
                    .tooltip(hint(move || queued.get().1)),
            )
            .child(
                chrome_button(
                    Icon::Close,
                    REMOVE_ICON_SIZE,
                    "Remove",
                    Tone::Danger,
                    unqueue,
                )
                .w(px(BAR_CELL_WIDTH))
                .border_l_1()
                .border_color(move || theme().border),
            )
    };
    when(some, move || {
        scroll()
            .w_full()
            .flex_shrink_0()
            .max_h(px(MOST_QUEUED * (STRIP_HEIGHT + CHROME_BORDER_WIDTH)))
            .child(each(waiting, |(id, _): &(u32, SharedString)| *id, row))
    })
    .into_element()
}

/// A message in one line: its text, or the files it is made of.
fn says(draft: &Draft) -> SharedString {
    let text = one_line(&draft.text);
    if text.is_empty() {
        let names = draft.files.iter().map(|file| format::file_name(file));
        names.collect::<Vec<_>>().join(", ").into()
    } else {
        text
    }
}

/// The files that go with the message, cells of one strip.
pub(super) fn files(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let attached = store.select(move |model| {
        model
            .desk(thread)
            .map(|desk| {
                let files = desk.draft.files.iter().cloned();
                files.enumerate().collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let some = computed(move || attached.with(|files| !files.is_empty()));
    let cell = move |file: ReadSignal<(usize, SharedString)>, _: ReadSignal<usize>| {
        let detach = move || {
            let (at, _) = file.get_untracked();
            store.dispatch(Message::Threads(ThreadMessage::Detached(thread, at)));
        };
        view()
            .h_full()
            .max_w(px(FILE_WIDTH))
            .flex_row()
            .items_center()
            .gap(px(STRIP_GAP))
            .pl(px(PADDING_X))
            .border_r_1()
            .border_color(move || theme().border)
            .child(
                Icon::Attach
                    .view(REMOVE_ICON_SIZE)
                    .text_color(tokens::text_faint),
            )
            .child(
                text(move || format::file_name(&file.get().1))
                    .min_w(px(0.0))
                    .text_size(px(STRIP_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().foreground)
                    .tooltip(hint(move || format::path(&file.get().1))),
            )
            .child(
                chrome_button(
                    Icon::Close,
                    REMOVE_ICON_SIZE,
                    "Remove file",
                    Tone::Danger,
                    detach,
                )
                .w(px(STRIP_HEIGHT)),
            )
    };
    when(some, move || {
        scroll()
            .horizontal()
            .w_full()
            .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .border_b_1()
            .border_color(move || theme().border)
            .child(view().h_full().flex_row().child(each(
                attached,
                |(at, _): &(usize, SharedString)| *at,
                cell,
            )))
    })
    .into_element()
}
