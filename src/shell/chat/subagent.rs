//! What the tab of an agent that another one handed work to has around its
//! conversation: over it whose it is, what it is to do and the cell that
//! stops it; under it a field to tell it something, while it works.
//!
//! ```text
//! │ Subagent of │ Fix login │                                  │ ■ │  32
//! │ › Read the tests of the login form                             │  28
//! ```

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::composer;
use super::row::{END_PADDING, MARK_COLUMN, ROW_HEIGHT, ROW_TEXT_SIZE};
use crate::model::chat::Message as ChatMessage;
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId, select, subagents};
use crate::shell::parts::{BAR_ICON_SIZE, STRIP_HEIGHT};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_button, hint, pressable, strip};

const PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;
const CHEVRON_SIZE: f32 = 10.0;
/// The task unfolded: its lines, and how much of the tab it takes before it
/// scrolls.
const TASK_LINE_HEIGHT: f32 = 17.0;
const TASK_PADDING_Y: f32 = 8.0;
const MOST_TASK: f32 = 220.0;
/// What was not sent takes before it scrolls.
const MOST_UNSENT: f32 = 120.0;

/// What is over the conversation of `thread`, and what is under it.
pub(super) fn frame(thread: ThreadId) -> [AnyElement; 2] {
    let over = view()
        .w_full()
        .flex_shrink_0()
        .child(whose(thread, "Subagent of"))
        .child(task(thread));
    [over.into_element(), under(thread).into_element()]
}

/// The thread it works for or is about, as `says` tells, which a press shows;
/// and the stop of a subagent, whose composer has none.
pub(super) fn whose(thread: ThreadId, says: &'static str) -> View {
    let here = here();
    let Here { store, .. } = here;
    let border = move || theme().border;
    let parent = store.peek(|model| subagents::top(model, thread));
    let title = store.select(move |model| select::tab_title(model, Kind::Thread(parent)));
    let works = store.select(move |model| {
        let of = model.threads.get(&thread);
        of.is_some_and(|of| of.status.in_turn() && !of.is_side_questions())
    });
    let show = button()
        .h_full()
        .min_w(px(0.0))
        .flex_shrink(1.0)
        .justify_center()
        .px(px(PADDING))
        .border_l_1()
        .border_r_1()
        .border_color(border);
    view()
        .w_full()
        .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_row()
        .items_center()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(
            text(says)
                .flex_shrink_0()
                .px(px(PADDING))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
        .child(
            pressable!(show, background)
                .accessibility_label(move || SharedString::from(format!("Show {}", title.get())))
                .tooltip(hint(move || title.get()))
                .on_press(move || here.show(Kind::Thread(parent)))
                .child(
                    text(move || title.get())
                        .text_size(px(TEXT_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .text_color(move || theme().primary),
                ),
        )
        .child(view().flex_1())
        .child(when(works, move || {
            chrome_button(
                Icon::Stop,
                BAR_ICON_SIZE,
                "Stop this subagent",
                Tone::Danger,
                move || here.dispatch(Message::Threads(ThreadMessage::Stopped(thread))),
            )
            .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .border_l_1()
            .border_color(border)
        }))
}

/// What it is to do in a line, which unfolds to all of it.
fn task(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let task = store.select(move |model| subagents::task(model, thread));
    let line = store.select(move |model| subagents::task_line(model, thread));
    let known = computed(move || line.with(|line| !line.is_empty()));
    let unfolded = store.select(move |model| {
        let of = model.threads.get(&thread);
        of.is_some_and(|of| of.view.task_unfolded)
    });
    let chevron = move || {
        if unfolded.get() {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        }
        .view(CHEVRON_SIZE)
        .text_color(tokens::text_faint)
    };
    let row = move || {
        let row = button()
            .w_full()
            .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_row()
            .items_center()
            .pr(px(END_PADDING))
            .border_b_1()
            .border_color(border);
        pressable!(row, card)
            .accessibility_label("Task")
            .on_press(move || store.dispatch(Message::Chat(ChatMessage::TaskFlipped(thread))))
            .child(
                view()
                    .w(px(MARK_COLUMN))
                    .flex_shrink_0()
                    .items_center()
                    .child(dynamic(chevron)),
            )
            .child(
                text(move || line.get())
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(ROW_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground),
            )
    };
    let whole = move || {
        scroll()
            .w_full()
            .max_h(px(MOST_TASK))
            .bg(move || theme().card)
            .border_b_1()
            .border_color(border)
            .child(
                text(move || task.with(|task| task.whole.clone()))
                    .pl(px(MARK_COLUMN))
                    .pr(px(END_PADDING))
                    .py(px(TASK_PADDING_Y))
                    .text_size(px(ROW_TEXT_SIZE))
                    .line_height(px(TASK_LINE_HEIGHT))
                    .select_text()
                    .text_color(move || theme().foreground),
            )
    };
    view()
        .w_full()
        .child(when(known, row))
        .child(when(move || known.get() && unfolded.get(), whole))
}

/// A field to tell it something, under why it did not get what is in it, or,
/// once it ended, that it did, under what was still to be told.
fn under(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let ended = store.select(move |model| subagents::ended(model, thread));
    let refused = store.select(move |model| subagents::refused(model, thread));
    let unsent = store.select(move |model| match subagents::ended(model, thread) {
        Some(_) => select::unsent(model, thread),
        None => String::new(),
    });
    view()
        .w_full()
        .flex_shrink_0()
        .child(dynamic(move || {
            refused.get().map(|why| {
                strip(format!("Not sent. {why}"))
                    .bg(move || theme().card)
                    .border_t_1()
                    .border_color(border)
            })
        }))
        .child(when(
            move || unsent.with(|text| !text.trim().is_empty()),
            move || {
                scroll()
                    .w_full()
                    .max_h(px(MOST_UNSENT))
                    .border_t_1()
                    .border_color(border)
                    .child(
                        text(move || SharedString::from(unsent.get()))
                            .px(px(PADDING))
                            .py(px(TASK_PADDING_Y))
                            .text_size(px(ROW_TEXT_SIZE))
                            .line_height(px(TASK_LINE_HEIGHT))
                            .select_text()
                            .text_color(move || theme().foreground),
                    )
            },
        ))
        .child(dynamic(move || {
            let ended = ended.get();
            untracked(|| match ended {
                None => composer::telling(thread),
                Some(how) => strip(format!("{how}. It takes no more messages."))
                    .bg(move || theme().card)
                    .border_t_1()
                    .border_color(border),
            })
        }))
}
