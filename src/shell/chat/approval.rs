//! What the agent waits for, answered in place: something to be allowed, or
//! a question. While it waits it is a strip that cannot be missed; settled,
//! a row like any other. The Agents tab answers with the same cells.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::row::{self, END_PADDING, Line, Loudness, MARK_COLUMN, Mark, Outcome, mark_cell};
use super::{prose, tools};
use crate::agent::{ApprovalRequest, Decision, Question, RequestId, Tool};
use crate::model::conversation::{Answer, Entry, EntryKind};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, accent_button, button, caption, hint, pressable};

const CELLS_HEIGHT: f32 = 32.0;
const TITLE_SIZE: f32 = 12.0;
const TEXT_SIZE: f32 = 11.0;
const TEXT_LINE_HEIGHT: f32 = 16.0;
const AGO_SIZE: f32 = 10.0;
const PADDING_Y: f32 = 8.0;
const CHOICE_PADDING: f32 = 10.0;

/// Something the agent may not do before the user says so.
pub(super) fn approval(thread: ThreadId, id: EntryId) -> impl IntoElement {
    let Here { store, .. } = here();
    let awaited = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Approval {
            asked,
            answer: Answer::Awaited,
        } => Some(asked.clone()),
        _ => None,
    });
    let line = store.entry(thread, id, decided);
    view().w_full().child(dynamic(move || {
        let awaited = awaited.get();
        untracked(|| match awaited {
            Some(asked) => wish(thread, id, &asked),
            None => row::plain(line),
        })
    }))
}

/// What the row of a decided approval says.
fn decided(entry: &Entry) -> Line {
    let EntryKind::Approval { asked, answer } = &entry.kind else {
        return Line::default();
    };
    let (icon, loudness, verb, how) = match answer {
        Answer::Awaited => return Line::default(),
        Answer::Given(Decision::AllowOnce) => (Icon::Check, Loudness::Quiet, "Allowed", "Once"),
        Answer::Given(Decision::AllowAlways) => (Icon::Check, Loudness::Quiet, "Allowed", "Always"),
        Answer::Given(Decision::Deny) => (Icon::Close, Loudness::Bad, "Denied", ""),
        Answer::Withdrawn => (Icon::Question, Loudness::Faint, "Asked", "Not answered"),
    };
    Line {
        mark: Mark::Of(icon, loudness),
        verb: verb.into(),
        target: asked.tool.target().clone(),
        code: true,
        outcome: Outcome::Said(how.into(), Loudness::Faint),
        ..Line::default()
    }
}

/// What the agent asks to do, why, and the cells that decide it.
fn wish(thread: ThreadId, id: EntryId, asked: &ApprovalRequest) -> View {
    let wants = match &asked.tool {
        Tool::Command { .. } => "Wants to run a command",
        Tool::Read { .. } => "Wants to read a file",
        Tool::Search { .. } => "Wants to search",
        Tool::Edit(_) => "Wants to edit a file",
    };
    let target = asked.tool.target().clone();
    let strip = waiting(thread, id, wants.into(), Some(asked.reason.clone())).child(
        prose::printed(move || target.clone())
            .pl(px(MARK_COLUMN))
            .pr(px(END_PADDING))
            .pb(px(PADDING_Y))
            .text_color(move || theme().foreground),
    );
    let strip = match &asked.tool {
        Tool::Edit(diff) => strip.child(
            view()
                .w_full()
                .border_t_1()
                .border_color(move || theme().border)
                .child(tools::diff(diff)),
        ),
        _ => strip.border_b_1(),
    };
    view()
        .w_full()
        .child(strip)
        .child(answers(thread, asked.request).bg(move || theme().card))
}

/// A strip for what waits for the user: what it is, more of it, and for
/// how long. The caller puts what it is about under it.
fn waiting(thread: ThreadId, id: EntryId, what: SharedString, more: Option<SharedString>) -> View {
    let Here { store, .. } = here();
    let at = store.peek(|model| {
        model
            .threads
            .get(&thread)
            .and_then(|of| of.conversation.get(id))
            .map_or(0, |entry| entry.at)
    });
    let ago = store.ago(move || at);
    let line = |says: SharedString, size: f32| {
        text(says)
            .text_size(px(size))
            .line_height(px(TEXT_LINE_HEIGHT))
            .select_text()
    };
    view()
        .w_full()
        .bg(tokens::warning_tint)
        .border_color(move || theme().border)
        .child(
            view()
                .w_full()
                .flex_row()
                .pr(px(END_PADDING))
                .child(mark_cell(|| Mark::Of(Icon::Warning, Loudness::Waiting)))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .pt(px((row::ROW_HEIGHT - TEXT_LINE_HEIGHT) / 2.0))
                        .pb(px(PADDING_Y))
                        .child(
                            line(what, TITLE_SIZE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens::warning),
                        )
                        .when_some(more, |column, more| {
                            column
                                .child(line(more, TEXT_SIZE).text_color(move || theme().foreground))
                        }),
                )
                .child(
                    view()
                        .h(px(row::ROW_HEIGHT))
                        .flex_shrink_0()
                        .justify_center()
                        .ml(px(END_PADDING))
                        .child(
                            caption(move || ago.get(), AGO_SIZE)
                                .tabular_nums()
                                .text_color(tokens::warning),
                        ),
                ),
        )
}

/// Allow once, Always allow, Deny.
pub(in crate::shell) fn answers(thread: ThreadId, request: RequestId) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let decide = move |decision| {
        store.dispatch(Message::Threads(ThreadMessage::Decided {
            thread,
            request,
            decision,
        }));
    };
    view()
        .w_full()
        .h(px(CELLS_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_row()
        .border_b_1()
        .border_color(border)
        .child(
            accent_button("Allow once", move || decide(Decision::AllowOnce))
                .border_r_1()
                .border_color(border),
        )
        .child(
            button("Always allow", move || decide(Decision::AllowAlways))
                .border_r_1()
                .border_color(border),
        )
        .child(
            button("Deny", move || decide(Decision::Deny))
                .border_r_1()
                .border_color(border),
        )
}

/// A question the agent cannot answer itself: a choice, or what is typed in
/// the composer.
pub(super) fn question(thread: ThreadId, id: EntryId) -> impl IntoElement {
    let Here { store, .. } = here();
    let awaited = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Question {
            asked,
            answer: Answer::Awaited,
        } => Some(asked.clone()),
        _ => None,
    });
    let line = store.entry(thread, id, answered);
    view().w_full().child(dynamic(move || {
        let awaited = awaited.get();
        untracked(|| match awaited {
            Some(Question {
                request,
                text,
                choices: offered,
            }) => view()
                .w_full()
                .child(
                    waiting(
                        thread,
                        id,
                        text,
                        Some("Pick an answer, or write your own.".into()),
                    )
                    .border_b_1(),
                )
                .child(choices(thread, request, offered).bg(move || theme().card)),
            None => row::plain(line),
        })
    }))
}

/// What the row of an answered question says.
fn answered(entry: &Entry) -> Line {
    let EntryKind::Question { asked, answer } = &entry.kind else {
        return Line::default();
    };
    match answer {
        Answer::Awaited => Line::default(),
        Answer::Given(answer) => Line {
            mark: Mark::Of(Icon::Question, Loudness::Quiet),
            verb: "Answered".into(),
            target: answer.clone(),
            note: asked.text.clone(),
            ..Line::default()
        },
        Answer::Withdrawn => Line {
            mark: Mark::Of(Icon::Question, Loudness::Faint),
            verb: "Asked".into(),
            target: asked.text.clone(),
            outcome: Outcome::Said("Not answered".into(), Loudness::Faint),
            ..Line::default()
        },
    }
}

/// The answers a question offers, as cells; those that do not fit beside
/// one another go on a line of their own.
pub(in crate::shell) fn choices(
    thread: ThreadId,
    request: RequestId,
    choices: Vec<SharedString>,
) -> View {
    let Here { store, .. } = here();
    let cell = |choice: SharedString| {
        let answer = choice.clone();
        let cell = nsh_base::button()
            .h(px(CELLS_HEIGHT + CHROME_BORDER_WIDTH))
            .max_w(relative(1.0))
            .flex_shrink_0()
            .justify_center()
            .px(px(CHOICE_PADDING))
            .border_r_1()
            .border_b_1()
            .border_color(move || theme().border);
        pressable!(cell, background)
            .accessibility_label(choice.clone())
            .tooltip(hint(choice.clone()))
            .on_press(move || {
                store.dispatch(Message::Threads(ThreadMessage::Replied {
                    thread,
                    request,
                    text: answer.clone(),
                }));
            })
            .child(
                text(choice)
                    .text_size(px(TEXT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .number_of_lines(1)
                    .text_color(move || theme().primary),
            )
    };
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .children(choices.into_iter().map(cell).collect::<Vec<_>>())
        // The line under the last of them goes on to the edge.
        .child(
            view()
                .flex_1()
                .h(px(CELLS_HEIGHT + CHROME_BORDER_WIDTH))
                .border_b_1()
                .border_color(move || theme().border),
        )
}
