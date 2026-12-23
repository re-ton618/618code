//! The composer along the bottom of a thread's tab: the field and, under it,
//! what the message is written with at the left, what it can take along and
//! the cell that sends it at the right.
//!
//! While the thread works it is one line ([`compact()`]), if Settings has it
//! so, and the conversation gets its room. Pointed at, typed in or given
//! the keyboard, it opens over the end of the conversation: that stays where
//! it is, and the composer closes again once it is let go. Only where the
//! end is an approval to give does it take its room instead: the answers are
//! to stay in view.
//!
//! The field is there in either form, and keeps the keyboard and its caret:
//! typing alone opens it.

use std::time::Duration;

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::compact::{self, compact, one_line};
use super::menus::{self, Menus};
use crate::model::chat::{self, Message as ChatMessage};
use crate::model::select;
use crate::model::settings::WhileWorking;
use crate::model::thread::{Draft, Queued};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Status, ThreadId};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, caption, chrome_button, hint, selection};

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
/// A tab narrower than this has icons for its model and its folder.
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
/// What the clip attaches, one after the other: no file is read.
const FILES: [&str; 4] = ["screenshot.png", "error.log", "README.md", "notes.txt"];
/// The level of what the microphone would hear: bars two wide and one
/// apart, the newest at the right.
const BARS: i64 = 24;
const BAR_WIDTH: f32 = 2.0;
const BAR_STEP: f32 = 3.0;
const LEVEL_HEIGHT: f32 = 18.0;
const LEVEL_TICK: Duration = Duration::from_millis(80);
const LISTENED_SIZE: f32 = 10.0;
const LISTENED_WIDTH: f32 = 36.0;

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
    let over = computed(move || compacts.get() && status.get() == Status::Running);
    let listens = store.select(move |model| chat::listening(model, thread).is_some());
    let menus = Menus::new();
    let pointed = signal(false);
    let small = computed(move || {
        let used = pointed.get() || written.get() || listens.get() || menus.is_open();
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
    let border = move || theme().border;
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
        .child(view().w_full().flex_row().child(field(thread)))
        .child(
            view()
                .w_full()
                .h(px(CELLS_HEIGHT + CHROME_BORDER_WIDTH))
                .flex_row()
                .border_t_1()
                .border_color(border)
                .child(menus::cells(thread, spoken, menus))
                .child(view().flex_1())
                .child(attach_cell(thread))
                .child(microphone_cell(thread))
                // Under the cell that sends.
                .child(view().w(px(BAR_CELL_WIDTH)).flex_shrink_0()),
        );
    let dock = view()
        .w_full()
        .flex_shrink_0()
        .justify_end()
        .style_when(over, |s| {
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
                .child(send_cell(thread)),
        );
    let room = when(over, || {
        view()
            .w_full()
            .h(px(compact::HEIGHT))
            .flex_shrink_0()
            .pointer_events(PointerEvents::None)
    });
    [room.into_element(), dock.into_element()]
}

/// The field, under the messages that wait to be sent. It grows upward with
/// its text.
fn field(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { field, written } = store.composer(thread);
    let draft = store.select(move |model| select::draft(model, thread));
    let listens = store.select(move |model| chat::listening(model, thread).is_some());
    let placeholder = store.select(move |model| {
        if chat::listening(model, thread).is_some() {
            return "Listening\u{2026} (simulated)".to_owned();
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
            Status::Idle | Status::Done | Status::Failed => format!("Message {name}\u{2026}"),
        }
    });
    let height = signal(LINE_HEIGHT);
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
            // It keeps the keyboard, for what is typed next.
            written.set(false);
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
        .child(queue(thread))
        .child(files(thread))
        .child(
            view()
                .w_full()
                .flex_row()
                .transition_colors()
                .focus_within(|s| s.bg(move || theme().background))
                .child(field)
                .child(when(listens, move || level(thread))),
        )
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
        draft.attachments.join(", ").into()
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
                let files = desk.draft.attachments.iter().cloned();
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
                text(move || file.get().1)
                    .min_w(px(0.0))
                    .text_size(px(STRIP_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().foreground)
                    .tooltip(hint(move || file.get().1)),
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

/// How loud the bar number `bar` since the microphone was pressed is, from
/// 0 to 1: words of a few bars and the pauses between them. Nothing is
/// heard.
fn loudness(bar: i64) -> f32 {
    if bar < 0 {
        return 0.0;
    }
    let at = bar as f32;
    let word = ((at * 0.37).sin() + (at * 0.11).sin() * 0.6).max(0.0) / 1.6;
    let letter = 0.55 + 0.45 * (at * 1.9).sin() * (at * 0.83).cos();
    (word * letter).clamp(0.0, 1.0).sqrt()
}

/// What the microphone would hear, moving at the end of the field, and for
/// how long it has listened.
fn level(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let since = store.select(move |model| chat::listening(model, thread));
    let listened = store.elapsed(move || since.get());
    let ticks = signal(0i64);
    set_interval(LEVEL_TICK, move || ticks.update(|ticks| *ticks += 1));
    let bars = move || {
        let newest = ticks.get();
        (0..BARS).fold(
            Painter::new().fill_color(color(theme().primary)),
            |painter, bar| {
                let tall = (loudness(newest - BARS + 1 + bar) * LEVEL_HEIGHT).max(1.0);
                painter.fill_rect(
                    px(bar as f32 * BAR_STEP),
                    px((LEVEL_HEIGHT - tall) / 2.0),
                    px(BAR_WIDTH),
                    px(tall),
                )
            },
        )
    };
    view()
        .flex_shrink_0()
        .self_end()
        .h(px(LINE_HEIGHT + 2.0 * PADDING_Y))
        .flex_row()
        .items_center()
        .pr(px(PADDING_X))
        .role(AccessibilityRole::Image)
        .label("Listening")
        .child(
            canvas(bars)
                .w(px(BARS as f32 * BAR_STEP))
                .h(px(LEVEL_HEIGHT)),
        )
        .child(
            caption(move || listened.get(), LISTENED_SIZE)
                .w(px(LISTENED_WIDTH))
                .text_right()
                .tabular_nums()
                .text_color(move || theme().muted_foreground),
        )
}

/// Adds the next of [`FILES`] to the message.
fn attach_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    cell(Icon::Attach, "Attach a file", Tone::Quiet, move || {
        let attached = store.peek(|model| {
            let desk = model.desk(thread);
            desk.map_or(0, |desk| desk.draft.attachments.len())
        });
        let file = FILES[attached % FILES.len()].into();
        store.dispatch(Message::Threads(ThreadMessage::Attached(thread, file)));
    })
}

/// Listens, or no longer does.
fn microphone_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let listening = store.select(move |model| chat::listening(model, thread).is_some());
    dynamic(move || {
        let listening = listening.get();
        let (label, tone) = if listening {
            ("Stop listening", Tone::Accent)
        } else {
            ("Dictate", Tone::Quiet)
        };
        cell(Icon::Microphone, label, tone, move || {
            store.dispatch(Message::Chat(ChatMessage::MicrophonePressed(thread)));
        })
        .when(listening, |cell| cell.bg(tokens::chosen_tint))
        .into_element()
    })
}

/// What the last cell of a composer does.
#[derive(Clone, Copy, PartialEq)]
enum Sends {
    Nothing,
    Message,
    Stop,
}

/// Sends what is typed; stops the turn that runs while nothing is.
fn send_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { written, .. } = store.composer(thread);
    let sends = store.select(move |model| {
        if model.can_send(thread) {
            Sends::Message
        } else if select::status(model, thread).in_turn() {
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
            Status::Failed,
            Status::AwaitsAnswer,
        ] {
            assert!(!compact(status), "{status:?}");
        }
        assert!(!makes_room(Status::Running, WhileWorking::Full));
    }

    #[test]
    fn the_level_has_words_and_pauses() {
        let heard: Vec<f32> = (0..200).map(loudness).collect();
        assert!(heard.iter().all(|level| (0.0..=1.0).contains(level)));
        assert!(heard.iter().any(|&level| level > 0.5));
        assert!(heard.windows(4).any(|pause| pause == [0.0; 4]));
        assert_eq!(loudness(-1), 0.0);
    }
}
