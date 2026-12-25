//! What the agent waits for, answered in place: something to be allowed, or
//! a question. While it waits it is a strip that cannot be missed; settled,
//! a row like any other. The Agents tab answers with the same cells. On a phone
//! the strip is over the message box ([`waits`]), and the conversation has a row
//! that tells of it.

use nsh_base::{ButtonElement, theme};
use nsh_core::element::KeyboardTaps;
use nsh_core::prelude::*;

use super::find::in_line;
use super::row::{self, END_PADDING, Line, Loudness, Mark, Outcome, mark_cell, mark_column};
use super::{prose, tools};
use crate::agent::{ApprovalRequest, Decision, Question, RequestId, Tool};
use crate::model::chrome;
use crate::model::conversation::{Answer, Entry, EntryKind};
use crate::model::find::in_a_line;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::{Here, here, phone};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, accent_button, button, caption, hint, pressable};

const PADDING_Y: f32 = 8.0;
/// How much of a phone's page what is to be allowed takes before it scrolls,
/// and a question with all of its choices.
const WISH_SHARE: f32 = 1.0 / 3.0;
const QUESTION_SHARE: f32 = 0.5;

/// The cells that decide what is to be allowed, and those of a question.
fn answers_height() -> f32 {
    phone::size(32.0, 52.0)
}

fn choice_height() -> f32 {
    phone::size(32.0, 48.0)
}

fn title_size() -> f32 {
    phone::size(12.0, 15.0)
}

fn text_size() -> f32 {
    phone::size(11.0, 14.0)
}

fn text_line_height() -> f32 {
    phone::size(16.0, 20.0)
}

fn ago_size() -> f32 {
    phone::size(10.0, 12.0)
}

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
    let line = in_line(thread, id, store.entry(thread, id, decided));
    view().w_full().child(dynamic(move || {
        let awaited = awaited.get();
        untracked(|| match awaited {
            Some(asked) if !phone::is_drawn() => {
                wish(thread, Some(asked_ago(thread, id)), &asked, None)
            }
            _ => row::plain(line),
        })
    }))
}

/// The row of what waits for the user somewhere else.
fn waited_for(verb: &'static str, target: SharedString, code: bool) -> Line {
    Line {
        mark: Mark::Of(Icon::Warning, Loudness::Waiting),
        verb: verb.into(),
        target,
        code,
        outcome: Outcome::Said("Waits for you".into(), Loudness::Waiting),
        ..Line::default()
    }
}

/// What the row of a decided approval says.
fn decided(entry: &Entry) -> Line {
    let EntryKind::Approval { asked, answer } = &entry.kind else {
        return Line::default();
    };
    let of_folder = asked.request == RequestId::FOLDER;
    let (icon, loudness, verb, how) = match answer {
        Answer::Given(Decision::Deny) if of_folder => {
            (Icon::Close, Loudness::Quiet, "Left out", "")
        }
        Answer::Given(_) if of_folder => (Icon::Check, Loudness::Quiet, "Allowed", ""),
        Answer::Awaited => return waited_for("Asks", asked.tool.target(), true),
        Answer::Given(Decision::AllowOnce) => (Icon::Check, Loudness::Quiet, "Allowed", "Once"),
        Answer::Given(Decision::AllowAlways) => (Icon::Check, Loudness::Quiet, "Allowed", "Always"),
        Answer::Given(Decision::Deny) => (Icon::Close, Loudness::Bad, "Denied", ""),
        Answer::Withdrawn => (Icon::Question, Loudness::Faint, "Asked", "Not answered"),
    };
    Line {
        mark: Mark::Of(icon, loudness),
        verb: verb.into(),
        target: asked.tool.target(),
        code: !of_folder,
        outcome: Outcome::Said(how.into(), Loudness::Faint),
        ..Line::default()
    }
}

/// What the agent asks to do, why, and the cells that decide it. On a phone's
/// page, which is `down` tall, what it is about scrolls.
fn wish(
    thread: ThreadId,
    ago: Option<Memo<SharedString>>,
    asked: &ApprovalRequest,
    down: Option<ReadSignal<f32>>,
) -> View {
    let wants = match &asked.tool {
        Tool::Command { .. } => "Wants to run a command",
        Tool::Read { .. } => "Wants to read a file",
        Tool::Search { .. } => "Wants to search",
        Tool::Edit(files) if files.len() > 1 => "Wants to edit files",
        Tool::Edit(_) => "Wants to edit a file",
        Tool::Write(_) => "Wants to write a file",
        Tool::Other { .. } => "Wants to use a tool",
        Tool::Brought(_) => "This folder brings code of its own",
    };
    let target = match &asked.tool {
        Tool::Other { name, about } if !about.is_empty() => format!("{name}\n{about}").into(),
        Tool::Brought(brought) => brought.files.clone(),
        tool => tool.target(),
    };
    let reason = Some(asked.reason.clone()).filter(|reason| !reason.is_empty());
    let strip = waiting(ago, wants.into(), reason);
    let about = prose::printed(move || target.clone())
        .pl(px(mark_column()))
        .pr(px(END_PADDING))
        .pb(px(PADDING_Y))
        .text_color(move || theme().foreground);
    let files = asked.tool.files();
    let has_lines = files.iter().any(|file| !file.lines.is_empty());
    if let Some(down) = down {
        let about = scroll()
            .keyboard_taps(KeyboardTaps::Handled)
            .w_full()
            .max_h(move || px(down.get() * WISH_SHARE))
            .border_b_1()
            .border_color(move || theme().border)
            .child(about)
            .when(has_lines, |about| {
                // All of it scrolls, not each file by itself.
                about.child(
                    view()
                        .w_full()
                        .border_t_1()
                        .border_color(move || theme().border)
                        .child(tools::diffs(files, f32::MAX)),
                )
            });
        return view()
            .w_full()
            .child(strip.child(about))
            .child(answers(thread, asked.request, asked.always).bg(move || theme().card));
    }
    let strip = strip.child(about);
    let strip = if has_lines {
        strip.child(
            view()
                .w_full()
                .border_t_1()
                .border_color(move || theme().border)
                .child(tools::diffs(files, tools::most_height())),
        )
    } else {
        strip.border_b_1()
    };
    view()
        .w_full()
        .child(strip)
        .child(answers(thread, asked.request, asked.always).bg(move || theme().card))
}

/// What is asked of the folder of a thread that has no turn: over its message
/// box, whatever the thread shows.
pub(super) fn of_folder(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let asked = store.select(move |model| model.threads.get(&thread)?.of_folder.clone());
    dynamic(move || {
        let asked = asked.get()?;
        let strip = untracked(|| wish(thread, None, &asked, None));
        let border = move || theme().border;
        // The message box has a line of its own over it.
        let strip = strip.mb(px(-CHROME_BORDER_WIDTH)).flex_shrink_0();
        Some(strip.border_t_1().border_color(border))
    })
}

/// What waits for the user in a thread on a phone, the last asked first, or what
/// is asked of its folder: over the message box, where the thumb is, while the
/// conversation scrolls. The page is `down` tall.
pub(in crate::shell) fn waits(thread: ThreadId, down: ReadSignal<f32>) -> impl IntoElement {
    let Here { store, .. } = here();
    let entry = store.select(move |model| chrome::asks_at(model, thread));
    let of_folder = store.select(move |model| model.threads.get(&thread)?.of_folder.clone());
    let border = move || theme().border;
    dynamic(move || {
        let (entry, of_folder) = (entry.get(), of_folder.get());
        let what = untracked(|| match (entry, of_folder) {
            (Some(entry), _) => Some(asked(thread, entry, down).into_element()),
            (None, Some(of_folder)) => {
                Some(wish(thread, None, &of_folder, Some(down)).into_element())
            }
            (None, None) => None,
        })?;
        // The message box has a line of its own over it.
        let strip = view().w_full().flex_shrink_0().child(what);
        Some(
            strip
                .mb(px(-CHROME_BORDER_WIDTH))
                .border_t_1()
                .border_color(border),
        )
    })
}

/// What the entry at `id` asks, with what answers it.
fn asked(thread: ThreadId, id: EntryId, down: ReadSignal<f32>) -> impl IntoElement {
    let Here { store, .. } = here();
    // More may be learned of what it is about while it waits.
    let kind = store.entry(thread, id, |entry| match &entry.kind {
        kind @ (EntryKind::Approval { .. } | EntryKind::Question { .. }) => Some(kind.clone()),
        _ => None,
    });
    dynamic(move || {
        let kind = kind.get()?;
        untracked(|| match kind {
            EntryKind::Approval { asked, .. } => {
                Some(wish(thread, Some(asked_ago(thread, id)), &asked, Some(down)).into_element())
            }
            EntryKind::Question { asked, .. } => {
                let asks = scroll()
                    // What is typed may be the answer to it.
                    .keyboard_taps(KeyboardTaps::Always)
                    .w_full()
                    .max_h(move || px(down.get() * QUESTION_SHARE))
                    .child(asks(thread, id, asked));
                Some(asks.into_element())
            }
            _ => None,
        })
    })
}

/// How long the entry waits.
fn asked_ago(thread: ThreadId, id: EntryId) -> Memo<SharedString> {
    let Here { store, .. } = here();
    let at = store.peek(|model| {
        model
            .threads
            .get(&thread)
            .and_then(|of| of.conversation.get(id))
            .map_or(0, |entry| entry.at)
    });
    store.ago(move || at)
}

/// A strip for what waits for the user: what it is, more of it, and for
/// how long. The caller puts what it is about under it.
fn waiting(
    ago: Option<Memo<SharedString>>,
    what: SharedString,
    more: Option<SharedString>,
) -> View {
    let line = |says: SharedString, size: f32| {
        text(says)
            .text_size(px(size))
            .line_height(px(text_line_height()))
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
                .child(mark_cell(row::still_height(), || {
                    Mark::Of(Icon::Warning, Loudness::Waiting)
                }))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .pt(px((row::still_height() - text_line_height()) / 2.0))
                        .pb(px(PADDING_Y))
                        .child(
                            line(what, title_size())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens::warning),
                        )
                        .when_some(more, |column, more| {
                            column.child(
                                line(more, text_size()).text_color(move || theme().foreground),
                            )
                        }),
                )
                .children(ago.map(|ago| {
                    view()
                        .h(px(row::still_height()))
                        .flex_shrink_0()
                        .justify_center()
                        .ml(px(END_PADDING))
                        .child(
                            caption(move || ago.get(), ago_size())
                                .tabular_nums()
                                .text_color(tokens::warning),
                        )
                })),
        )
}

/// Allow once, Always allow where it can `always` be, Deny; in words of its own
/// for the code of a folder. On a phone they share the width.
pub(in crate::shell) fn answers(thread: ThreadId, request: RequestId, always: bool) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let [allow, deny] = match request {
        RequestId::FOLDER => ["Let it run", "Go on without it"],
        _ => ["Allow once", "Deny"],
    };
    let decide = move |decision| {
        store.dispatch(Message::Threads(ThreadMessage::Decided {
            thread,
            request,
            decision,
        }));
    };
    let on_phone = phone::is_drawn();
    let cell = move |cell: ButtonElement, last: bool| {
        cell.when(!on_phone || !last, |cell| cell.border_r_1())
            .border_color(border)
            .when(on_phone, |cell| {
                cell.flex_1().min_w(px(0.0)).justify_center()
            })
    };
    let for_good = if on_phone { "Always" } else { "Always allow" };
    view()
        .w_full()
        .h(px(answers_height() + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(border)
        .child(cell(
            accent_button(allow, move || decide(Decision::AllowOnce)),
            false,
        ))
        .when(always, |cells| {
            cells.child(cell(
                button(for_good, move || decide(Decision::AllowAlways)),
                false,
            ))
        })
        .child(cell(button(deny, move || decide(Decision::Deny)), true))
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
    let line = in_line(thread, id, store.entry(thread, id, answered));
    view().w_full().child(dynamic(move || {
        let awaited = awaited.get();
        untracked(|| match awaited {
            Some(asked) if !phone::is_drawn() => asks(thread, id, asked),
            _ => row::plain(line),
        })
    }))
}

/// What the agent wants to know, and the answers it offers.
fn asks(thread: ThreadId, id: EntryId, asked: Question) -> View {
    let Question {
        request,
        text,
        choices: offered,
        many,
    } = asked;
    let how = match (offered.is_empty(), many) {
        (true, _) => "Write your answer in the message box.",
        (false, true) => "Pick any of them, or write your own.",
        (false, false) => "Pick an answer, or write your own.",
    };
    // A plan comes under what is asked of it.
    let (asks, more) = match text.split_once('\n') {
        Some((asks, more)) => (
            SharedString::from(asks.to_owned()),
            format!("{}\n\n{how}", more.trim()).into(),
        ),
        None => (text, how.into()),
    };
    view()
        .w_full()
        .child(waiting(Some(asked_ago(thread, id)), asks, Some(more)).border_b_1())
        .child(choices(thread, request, offered, many).bg(move || theme().card))
}

/// What the row of an answered question says.
fn answered(entry: &Entry) -> Line {
    let EntryKind::Question { asked, answer } = &entry.kind else {
        return Line::default();
    };
    match answer {
        Answer::Awaited => waited_for("Asks", in_a_line(&asked.text), false),
        Answer::Given(answer) => Line {
            mark: Mark::Of(Icon::Question, Loudness::Quiet),
            verb: "Answered".into(),
            target: in_a_line(answer),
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
/// one another go on a line of their own. Of `many`, those pressed are
/// picked, and one more cell sends them. On a phone each has a line, or as many
/// as it needs.
pub(in crate::shell) fn choices(
    thread: ThreadId,
    request: RequestId,
    choices: Vec<SharedString>,
    many: bool,
) -> View {
    let Here { store, .. } = here();
    if choices.is_empty() {
        return view();
    }
    let reply = move |text: SharedString| {
        store.dispatch(Message::Threads(ThreadMessage::Replied {
            thread,
            request,
            text,
        }));
    };
    let picked = signal(vec![false; choices.len()]);
    let on_phone = phone::is_drawn();
    let height = choice_height() + CHROME_BORDER_WIDTH;
    let cell = |label: SharedString| {
        let cell = nsh_base::button();
        let cell = if on_phone {
            cell.w_full().min_h(px(height)).py(px(PADDING_Y))
        } else {
            cell.h(px(height)).max_w(relative(1.0)).border_r_1()
        };
        let cell = cell
            .flex_shrink_0()
            .justify_center()
            .px(px(phone::size(10.0, phone::PADDING)))
            .border_b_1()
            .border_color(move || theme().border);
        pressable!(cell, background)
            .accessibility_label(label.clone())
            .tooltip(hint(label))
    };
    let says = |label: SharedString, color: fn() -> AdaptiveColor| {
        text(label)
            .text_size(px(text_size()))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!on_phone, |label| label.number_of_lines(1))
            .when(on_phone, |label| label.line_height(px(text_line_height())))
            .text_color(color)
    };
    let primary = || theme().primary;
    let all = stored(choices.clone());
    let choice = |(at, choice): (usize, SharedString)| {
        if !many {
            let answer = choice.clone();
            return cell(choice.clone())
                .on_press(move || reply(answer.clone()))
                .child(says(choice, primary));
        }
        let is = computed(move || picked.with(|picked| picked[at]));
        cell(choice.clone())
            .selected(is)
            .style_when(is, |s| s.bg(tokens::chosen_tint))
            .on_press(move || picked.update(|picked| picked[at] = !picked[at]))
            .child(says(choice, || theme().foreground))
    };
    let send = move || {
        let picked = picked.get_untracked();
        let picked = all.with(|all| {
            let labels = all.iter().zip(picked).filter(|(_, picked)| *picked);
            labels
                .map(|(label, _)| label.to_string())
                .collect::<Vec<_>>()
        });
        reply(picked.join("\n").into());
    };
    view()
        .w_full()
        .when(!on_phone, |cells| cells.flex_row().flex_wrap())
        .children(
            choices
                .into_iter()
                .enumerate()
                .map(choice)
                .collect::<Vec<_>>(),
        )
        .when(many, |cells| {
            cells.child(
                cell("Send answer".into())
                    .on_press(send)
                    .child(says("Send answer".into(), primary)),
            )
        })
        // The line under the last of them goes on to the edge.
        .when(!on_phone, |cells| {
            cells.child(
                view()
                    .flex_1()
                    .h(px(height))
                    .border_b_1()
                    .border_color(move || theme().border),
            )
        })
}
