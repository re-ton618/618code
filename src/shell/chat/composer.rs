//! The composer along the bottom of a thread's tab: one bar, the field
//! between what the message is written with at the left and what it can take
//! along and the cell that sends it at the right.
//!
//! While the thread works it is one line ([`compact()`]), if Settings has it
//! so, and the bar folds to that line: a light runs along it while the agent
//! works, and nothing else. Pointed at, typed in or given the keyboard, the
//! composer opens over the end of the conversation: the line keeps its room,
//! so what is above never moves. The composer closes again once it is let go.
//!
//! The field is there in either form, and keeps the keyboard and its caret:
//! typing alone opens it. A message sent leaves it open while it keeps the
//! keyboard.

use std::time::Duration;

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::compact::{self, compact, one_line};
use super::menus;
use crate::format;
use crate::model::select;
use crate::model::settings::WhileWorking;
use crate::model::thread::{Draft, Queued};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Status, ThreadId, subagents};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Popup, Tone, caption, chrome_button, hint, selection, strip};

/// One line of text, and what is over and under the field's lines: a field
/// of one line is as tall as a bar's cell.
const LINE_HEIGHT: f32 = 18.0;
const PADDING_X: f32 = 10.0;
const PADDING_Y: f32 = 10.0;
/// The most lines it grows to.
const MOST_LINES: f32 = 8.0;
const TEXT_SIZE: f32 = 12.0;
/// The cells under the field.
const CELLS_HEIGHT: f32 = 38.0;
/// How long the pointer is over the compact line before that opens, so that
/// one on its way to the bottom bar passes; and how long it may be off the
/// open composer before that closes.
const OPENS_AFTER: Duration = Duration::from_millis(90);
const CLOSES_AFTER: Duration = Duration::from_millis(250);
/// How the composer comes in over the line, and goes: in milliseconds, and
/// from how far under its place.
const OPENS_MS: f32 = 140.0;
const RISE: f32 = 10.0;
/// A tab narrower than this has an icon for its model.
const NARROW: f32 = 420.0;
/// A strip over the field: a message that waits, or the files that go with
/// the one being written.
const STRIP_HEIGHT: f32 = 28.0;
const STRIP_TEXT_SIZE: f32 = 11.0;
const STRIP_GAP: f32 = 8.0;
const TAG_SIZE: f32 = 9.0;
/// "NEXT" and "THEN" take the same room, with what is around them.
const TAG_WIDTH: f32 = 46.0;
const TAG_SPACING: f32 = 0.8;
const REMOVE_ICON_SIZE: f32 = 10.0;
/// The most messages that show waiting; the rest scroll.
const MOST_QUEUED: f32 = 4.0;
const FILE_WIDTH: f32 = 180.0;
/// Whether the composer gives its room to the conversation. A thread that
/// waits for an answer in words has the whole of it.
fn makes_room(status: Status, composer: WhileWorking) -> bool {
    composer == WhileWorking::Compact && matches!(status, Status::Running | Status::AwaitsApproval)
}

/// The composer, and before it the room its line takes of the tab while it
/// opens over the conversation. Both are the tab's own children.
pub(super) fn composer(thread: ThreadId) -> [AnyElement; 2] {
    let Here { store, .. } = here();
    let Composer { written, .. } = store.composer(thread);
    let status = store.select(move |model| select::status(model, thread));
    let setting = store.select(|model| model.settings.composer);
    let compacts = computed(move || makes_room(status.get(), setting.get()));
    let choosing = Popup::new();
    let pointed = signal(false);
    let small = computed(move || {
        let used = pointed.get() || written.get() || choosing.is_open();
        compacts.get() && !used
    });

    // Only the last time the pointer came or went counts.
    let turns = stored(0u32);
    let owner = Owner::current();
    let point = move |on: bool| {
        let turn = turns.with(|turns| {
            *turns += 1;
            *turns
        });
        let after = if on { OPENS_AFTER } else { CLOSES_AFTER };
        owner.run(|| {
            set_timeout(after, move || {
                if turns.get() == turn {
                    pointed.set(on);
                }
            });
        });
    };

    let width = signal(NARROW);
    let spoken = computed(move || width.get() >= NARROW);
    // How tall the field's text is: the bar grows with it.
    let typed = signal(LINE_HEIGHT);
    let border = move || theme().border;
    let waits = store.select(move |model| subagents::waited_for(model, thread));
    let whole = view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(border)
        .opacity(move || if small.get() { 0.0_f32 } else { 1.0 })
        .translate_y(move || px(if small.get() { RISE } else { 0.0 }))
        .pointer_events(move || {
            if small.get() {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        })
        .transition()
        .duration(OPENS_MS)
        .ease_out()
        .child(when(waits, move || {
            strip("Sent once the subagents are done, as the permission changed.")
                .border_b_1()
                .border_color(border)
        }))
        .child(queue(thread))
        .child(files(thread))
        .child(
            view()
                .w_full()
                .h(move || px(typed.get() + 2.0 * PADDING_Y))
                .flex_row()
                .items_end()
                // The cells stay one bar high at the bottom as the field
                // grows upward with its text.
                .child(
                    view()
                        .h(px(CELLS_HEIGHT))
                        .flex_row()
                        .flex_shrink_0()
                        .child(menus::model(thread, spoken, choosing)),
                )
                .child(field(thread, typed))
                .child(
                    view()
                        .h(px(CELLS_HEIGHT))
                        .flex_row()
                        .flex_shrink_0()
                        .child(attach_cell(thread))
                        // Under the cell that sends.
                        .child(view().w(px(BAR_CELL_WIDTH)).flex_shrink_0()),
                ),
        );
    let dock = view()
        .w_full()
        .flex_shrink_0()
        .justify_end()
        // While compact it sits over the conversation, over the room the
        // compact line keeps: opening it never moves what is above.
        .style_when(compacts, |s| {
            s.absolute().left(px(0.0)).right(px(0.0)).bottom(px(0.0))
        })
        .style_when(small, |s| s.h(px(compact::HEIGHT)))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .on_mouse_enter(move |event: &MouseEvent| {
            // Not while a tab or a split is dragged over it.
            if event.pressed_button.is_none() {
                point(true);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| point(false))
        .child(when(compacts, move || compact(thread, width.read_only())))
        .child(whole)
        // One cell for both forms, always in the same place: it is where
        // the pointer finds it, whether the composer has opened yet or not.
        // Folded, only the light shows; the cell opens with the rest.
        .child(
            view()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .h(move || {
                    px(if small.get() {
                        compact::HEIGHT - CHROME_BORDER_WIDTH
                    } else {
                        CELLS_HEIGHT
                    })
                })
                .opacity(move || if small.get() { 0.0_f32 } else { 1.0 })
                .pointer_events(move || {
                    if small.get() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .transition()
                .duration(OPENS_MS)
                .ease_out()
                .child(send_cell(thread)),
        );
    let room = when(compacts, || {
        view()
            .w_full()
            .h(px(compact::HEIGHT))
            .flex_shrink_0()
            .pointer_events(PointerEvents::None)
    });
    [room.into_element(), dock.into_element()]
}

/// What is written to an agent that another one handed work to: how it works
/// is not the user's to choose, so there is a field and the cell that sends.
pub(super) fn telling(thread: ThreadId) -> View {
    let typed = signal(LINE_HEIGHT);
    view()
        .w_full()
        .h(move || px(typed.get() + 2.0 * PADDING_Y + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .items_end()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(field(thread, typed))
        .child(
            view()
                .h(px(CELLS_HEIGHT))
                .flex_shrink_0()
                .child(send_cell(thread)),
        )
}

/// The field, between the cells of the composer's bar. It grows taller with
/// its text.
fn field(thread: ThreadId, height: Signal<f32>) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { field, written } = store.composer(thread);
    let draft = store.select(move |model| select::draft(model, thread));
    let placeholder = store.select(move |model| {
        let of = model.threads.get(&thread);
        if let Some(handed) = of.filter(|of| of.parent.is_some()) {
            return format!("Tell {} something\u{2026}", handed.title);
        }
        let profile = model
            .desk(thread)
            .and_then(|desk| model.settings.profile(desk.setup.profile));
        let name = profile.map_or("the agent", |profile| profile.name.as_str());
        match select::status(model, thread) {
            Status::AwaitsAnswer => format!("Answer {name}\u{2026}"),
            Status::Running | Status::AwaitsApproval => {
                format!("Queue a message for {name}\u{2026}")
            }
            Status::Idle | Status::Done | Status::Failed { .. } => {
                format!("Message {name}\u{2026}")
            }
        }
    });
    let field = input()
        .element_ref(&field)
        .label("Message")
        .multiline(true)
        .submit_behavior(SubmitBehavior::Submit)
        .value(draft)
        .on_change(move |text: &str| {
            written.set(true);
            store.dispatch(Message::Threads(ThreadMessage::DraftChanged(
                thread,
                text.to_owned(),
            )));
        })
        .on_submit(move |_: &str| {
            store.dispatch(Message::Threads(ThreadMessage::Sent(thread)));
            // It keeps the keyboard, and stays open for what is typed next.
        })
        .on_focus(move || written.set(true))
        .on_blur(move || written.set(false))
        .on_content_size_change(move |size: &Size<Points>| {
            height.set(size.height.0.clamp(LINE_HEIGHT, MOST_LINES * LINE_HEIGHT));
        })
        .placeholder(placeholder)
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().card))
        .flex_1()
        .min_w(px(0.0))
        .h(move || px(height.get() + 2.0 * PADDING_Y))
        .px(px(PADDING_X))
        .py(px(PADDING_Y))
        .text_size(px(TEXT_SIZE))
        .line_height(px(LINE_HEIGHT))
        .text_color(move || theme().foreground);

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .transition_colors()
        .focus_within(|s| s.bg(move || theme().background))
        .child(field)
}

/// The messages that wait for the turn to end, the next one first.
fn queue(thread: ThreadId) -> AnyElement {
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
fn files(thread: ThreadId) -> AnyElement {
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

/// Lets files be chosen to go with the message.
fn attach_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    cell(Icon::Attach, "Attach files", Tone::Quiet, move || {
        store.attach(thread);
    })
}

/// What the last cell of a composer does.
#[derive(Clone, Copy, PartialEq)]
enum Sends {
    Nothing,
    Message,
    Stop,
}

/// Sends what is typed; stops the turn that runs while nothing is, unless
/// the tab has another cell for that.
fn send_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { written, .. } = store.composer(thread);
    let sends = store.select(move |model| {
        if model.can_send(thread) {
            Sends::Message
        } else if model
            .threads
            .get(&thread)
            .is_some_and(|of| of.status.in_turn() && of.parent.is_none())
        {
            Sends::Stop
        } else {
            Sends::Nothing
        }
    });
    dynamic(move || {
        let sends = sends.get();
        let (icon, label, tone) = match sends {
            Sends::Nothing => (Icon::Send, "Send", Tone::Quiet),
            Sends::Message => (Icon::Send, "Send", Tone::Accent),
            Sends::Stop => (Icon::Stop, "Stop", Tone::Danger),
        };
        cell(icon, label, tone, move || {
            store.dispatch(Message::Threads(match sends {
                Sends::Stop => ThreadMessage::Stopped(thread),
                Sends::Message | Sends::Nothing => ThreadMessage::Sent(thread),
            }));
            written.set(false);
        })
        .into_element()
    })
}

/// A cell at the end of a composer, with its left edge.
fn cell(
    icon: Icon,
    label: &'static str,
    tone: Tone,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    chrome_button(icon, BAR_ICON_SIZE, label, tone, on_press)
        .w(px(BAR_CELL_WIDTH))
        .border_l_1()
        .border_color(move || theme().border)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_makes_room_while_the_agent_works_and_not_while_words_are_wanted() {
        let compact = |status| makes_room(status, WhileWorking::Compact);
        assert!(compact(Status::Running) && compact(Status::AwaitsApproval));
        for status in [
            Status::Idle,
            Status::Done,
            Status::Failed { seen: true },
            Status::AwaitsAnswer,
        ] {
            assert!(!compact(status), "{status:?}");
        }
        assert!(!makes_room(Status::Running, WhileWorking::Full));
    }
}
