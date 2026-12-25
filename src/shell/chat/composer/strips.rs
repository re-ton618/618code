//! The strips over a composer's field: the messages that wait, and what goes
//! with the one being written, files and long pastes.

use nsh_base::theme;
use nsh_core::ResizeMode;
use nsh_core::element::KeyboardTaps;
use nsh_core::prelude::*;

use super::pastes;
use crate::format;
use crate::model::thread::Draft;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, ThreadId};
use crate::model::{computer, steering};
use crate::pictures::is_called_one;
use crate::shell::chat::compact::one_line;
use crate::shell::chat::row::whole;
use crate::shell::{Here, here, phone};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, caption, chrome_button, hint};

pub(super) fn padding_x() -> f32 {
    phone::size(10.0, phone::PADDING)
}

pub(super) fn strip_height() -> f32 {
    phone::size(28.0, phone::CELL_HEIGHT)
}

pub(super) fn strip_text_size() -> f32 {
    phone::size(11.0, 14.0)
}

pub(super) const STRIP_GAP: f32 = 8.0;

fn tag_size() -> f32 {
    phone::size(9.0, 12.0)
}

/// All tags take the same room, with what is around them.
fn tag_width() -> f32 {
    phone::size(50.0, 72.0)
}

const TAG_SPACING: f32 = 0.8;

pub(super) fn remove_icon_size() -> f32 {
    phone::size(10.0, 14.0)
}

/// The most messages that show waiting; the rest scroll.
const MOST_QUEUED: f32 = 4.0;
const FILE_WIDTH: f32 = 180.0;
/// A picture that goes with a message from a phone.
const THUMBNAIL: f32 = 32.0;

/// A message that is sent, and not said yet.
#[derive(Clone, PartialEq)]
struct Waits {
    number: u32,
    says: SharedString,
    how: How,
    /// The computer does not have it yet.
    sending: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// It is on its way into the turn that runs, or is to be taken back.
    Steers { taken_back: bool },
    /// It waits for its end. It is the `next` one, and could go into the turn.
    Queued { next: bool, can_steer: bool },
}

fn waiting(model: &Model, thread: ThreadId) -> Vec<Waits> {
    let Some(of) = model.threads.get(&thread) else {
        return Vec::new();
    };
    let sending = computer::waiting(model, thread);
    let is_sending = |number| sending.iter().any(|act| act.queued == Some(number));
    let steered = of.steered.iter().map(|steered| Waits {
        number: steered.message.id,
        says: says(&steered.message.draft),
        how: How::Steers {
            taken_back: steered.taken_back,
        },
        sending: is_sending(steered.message.id),
    });
    let queued = of.queue.iter().enumerate().map(|(at, queued)| Waits {
        number: queued.id,
        says: says(&queued.draft),
        how: How::Queued {
            next: at == 0,
            can_steer: steering::queued_can_steer(model, thread, queued.id),
        },
        sending: is_sending(queued.id),
    });
    steered.chain(queued).collect()
}

/// The messages on their way into the turn, and those that wait for its end,
/// the next one first.
pub(super) fn queue(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let waiting = store.select(move |model| waiting(model, thread));
    let some = computed(move || waiting.with(|waiting| !waiting.is_empty()));
    let row = move |waits: ReadSignal<Waits>, _: ReadSignal<usize>| {
        let how = computed(move || waits.get().how);
        let sending = computed(move || waits.get().sending);
        let send = move |message| store.dispatch(Message::Threads(message));
        let cell = |icon, label, tone, on_press: Box<dyn Fn()>| {
            chrome_button(icon, remove_icon_size(), label, tone, on_press)
                .w(px(strip_height() + CHROME_BORDER_WIDTH))
                .border_l_1()
                .border_color(move || theme().border)
        };
        let tag = move || match how.get() {
            How::Steers { .. } => "STEER",
            How::Queued { next: true, .. } => "NEXT",
            How::Queued { next: false, .. } => "THEN",
        };
        let number = waits.get_untracked().number;
        let cells = move || {
            let how = how.get();
            let cells: Vec<AnyElement> = match how {
                How::Steers { taken_back } => {
                    let where_it_is = if taken_back {
                        "Taking it back"
                    } else {
                        "On its way"
                    };
                    let told = text(where_it_is)
                        .text_size(px(strip_text_size()))
                        .number_of_lines(1)
                        .flex_shrink_0()
                        .px(px(padding_x()))
                        .text_color(tokens::text_faint);
                    let take_back = move || send(ThreadMessage::TakenBack(thread, number));
                    let back = cell(Icon::Close, "Take back", Tone::Danger, Box::new(take_back));
                    vec![told.into_element(), back.into_element()]
                }
                How::Queued { can_steer, .. } => {
                    let steer = can_steer.then(|| {
                        let steer = move || send(ThreadMessage::QueuedSteered(thread, number));
                        cell(Icon::Steer, "Steer now", Tone::Quiet, Box::new(steer))
                            .tooltip(hint("Send it into the turn that runs"))
                            .into_element()
                    });
                    let unqueue = move || send(ThreadMessage::Unqueued(thread, number));
                    let remove = cell(Icon::Close, "Remove", Tone::Danger, Box::new(unqueue));
                    steer.into_iter().chain([remove.into_element()]).collect()
                }
            };
            view()
                .h_full()
                .flex_row()
                .items_center()
                .flex_shrink_0()
                .children(cells)
        };
        view()
            .w_full()
            .h(px(strip_height() + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                caption(tag, tag_size())
                    .letter_spacing(AbsoluteLength::from(px(TAG_SPACING)))
                    .flex_shrink_0()
                    .w(px(tag_width()))
                    .pl(px(padding_x()))
                    .text_color(tokens::text_faint),
            )
            .child(
                whole(text(move || waits.get().says))
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(strip_text_size()))
                    .number_of_lines(1)
                    .pr(px(STRIP_GAP))
                    .text_color(move || theme().muted_foreground)
                    .tooltip(hint(move || waits.get().says)),
            )
            .child(when(sending, || {
                caption("Sending\u{2026}", tag_size())
                    .flex_shrink_0()
                    .px(px(padding_x()))
                    .text_color(tokens::text_faint)
            }))
            .child(dynamic(cells))
    };
    when(some, move || {
        scroll()
            .keyboard_taps(KeyboardTaps::Always)
            .w_full()
            .flex_shrink_0()
            .max_h(px(MOST_QUEUED * (strip_height() + CHROME_BORDER_WIDTH)))
            .child(each(waiting, |waits: &Waits| waits.number, row))
    })
    .into_element()
}

/// A message in one line: its text, or the files it is made of.
fn says(draft: &Draft) -> SharedString {
    let text = one_line(&draft.in_short());
    if draft.through_capri {
        format!("Through Capri: {text}").into()
    } else if text.is_empty() {
        let names = draft.files.iter().map(|file| format::file_name(file));
        names.collect::<Vec<_>>().join(", ").into()
    } else {
        text
    }
}

/// What goes with the message, cells of one strip: the files, then the pastes
/// that are folded.
pub(super) fn attached(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let files = store.select(move |model| {
        model
            .desk(thread)
            .map(|desk| {
                let files = desk.draft.files.iter().cloned();
                files.enumerate().collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let folded = store.select(move |model| pastes::folded(model, thread));
    let some = computed(move || {
        files.with(|files| !files.is_empty()) || folded.with(|pastes| !pastes.is_empty())
    });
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
            .pl(px(padding_x()))
            .border_r_1()
            .border_color(move || theme().border)
            .child(dynamic(move || {
                let (_, path) = file.get();
                let clip = || {
                    Icon::Attach
                        .view(remove_icon_size())
                        .text_color(tokens::text_faint)
                };
                if !phone::is_drawn() || !is_called_one(&path) {
                    return clip().into_element();
                }
                // There a picture is known by how it looks, not by its name, but
                // for one that came back from the computer: only that has it.
                let is_away = signal(false);
                when(is_away, clip)
                    .otherwise(move || {
                        image(path.clone())
                            .w(px(THUMBNAIL))
                            .h(px(THUMBNAIL))
                            .object_fit(ResizeMode::Cover)
                            .on_error(move |_: &str| is_away.set(true))
                    })
                    .into_element()
            }))
            .child(
                whole(text(move || format::file_name(&file.get().1)))
                    .min_w(px(0.0))
                    .text_size(px(strip_text_size()))
                    .number_of_lines(1)
                    .text_color(move || theme().foreground)
                    .tooltip(hint(move || format::path(&file.get().1))),
            )
            .child(
                chrome_button(
                    Icon::Close,
                    remove_icon_size(),
                    "Remove file",
                    Tone::Danger,
                    detach,
                )
                .w(px(strip_height())),
            )
    };
    when(some, move || {
        scroll()
            .keyboard_taps(KeyboardTaps::Always)
            .horizontal()
            .w_full()
            .h(px(strip_height() + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                view()
                    .h_full()
                    .flex_row()
                    .child(each(files, |(at, _): &(usize, SharedString)| *at, cell))
                    .child(pastes::cells(thread, folded)),
            )
    })
    .into_element()
}
