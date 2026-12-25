//! Finding words in a thread: the strip over its conversation, the marks in
//! its texts, and the way there. What is found is in [`crate::model::find`].
//!
//! ```text
//! │ ⌕ │ redis session                              2 of 14 │ ⌃ │ ⌄ │ × │  32
//! ```

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_base::{input, theme};
use nsh_core::RevealOptions;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use super::row::{Line, mark_column};
use crate::model::find::{self, Message as FindMessage, Part, Told};
use crate::model::turns::Row;
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::parts::{BAR_ICON_SIZE, STRIP_HEIGHT};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, Typing, caption, chrome_button, selection};
use crate::words::Marks;

const TEXT_SIZE: f32 = 12.0;
const COUNT_SIZE: f32 = 10.0;
const PADDING: f32 = 10.0;
/// What is found is in sight if it is no nearer to an end of the view than
/// this; else it is brought to this share of the view.
const EDGE: f32 = 32.0;
const SHARE: f32 = 1.0 / 3.0;
/// How often it is looked whether it is there, and how many times: rows are
/// measured as they come into view, which moves what is under them.
const LOOKS_APART: Duration = Duration::from_millis(16);
const LOOKS: usize = 30;

/// Where the one the user went to begins, among the texts of a thread's tab.
/// Provided over the whole conversation.
#[derive(Clone, Copy)]
pub(super) struct Place(ElementRef);

impl Place {
    pub(super) fn new() -> Self {
        Self(element_ref())
    }

    /// What shows nothing and is measured, right before the words.
    pub(super) fn mark(self) -> View {
        view().element_ref(&self.0).w(px(0.0)).h(px(1.0))
    }
}

/// What is to be marked in this text of the entry.
pub(super) fn marks(thread: ThreadId, id: EntryId, part: Part) -> Memo<Marks> {
    let Here { store, .. } = here();
    store.select(move |model| find::marks(model, thread, id, part))
}

/// The line of a row with what is to be marked in it.
pub(super) fn in_line(thread: ThreadId, id: EntryId, line: Memo<Line>) -> Memo<Line> {
    let target = marks(thread, id, Part::Target);
    let note = marks(thread, id, Part::Note);
    computed(move || Line {
        marks: [target.get(), note.get()],
        ..line.get()
    })
}

/// A piece of a text, as it is shown.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Piece {
    pub(super) text: SharedString,
    /// Where it is in the whole, in bytes.
    pub(super) at: usize,
    /// What tells that there is more before it, and after it.
    pub(super) before: &'static str,
    pub(super) after: &'static str,
}

/// What it `says`, with its marks.
pub(super) fn marked(says: Memo<SharedString>, marks: Memo<Marks>) -> Text {
    // A thought grows, and may be further than what was found in it.
    let marks = computed(move || says.with(|says| marks.with(|marks| marks.right_in(says))));
    let whole = computed(move || Piece {
        text: says.get(),
        ..Piece::default()
    });
    marked_piece(whole, marks)
}

/// The same for a piece of a text that does not change, with `marks` of the
/// whole.
pub(super) fn marked_piece(piece: Memo<Piece>, marks: Memo<Marks>) -> Text {
    let place = use_context::<Place>();
    let none = computed(move || {
        piece.with(|piece| marks.with(|of| !of.within(piece.at, piece.text.len())))
    });
    text(move || {
        if !none.get() {
            return SharedString::default();
        }
        piece.with(|piece| match (piece.before, piece.after) {
            ("", "") => piece.text.clone(),
            (before, after) => format!("{before}{}{after}", piece.text).into(),
        })
    })
    .child(dynamic(move || {
        if none.get() {
            return Vec::new();
        }
        let mut shown = Vec::new();
        piece.with(|piece| {
            shown.push(text(piece.before).into_element());
            marks.with(|marks| {
                for cut in marks.cut(piece.at, &piece.text) {
                    let words = text(cut.text.to_owned());
                    let Some(mark) = cut.mark else {
                        shown.push(words.into_element());
                        continue;
                    };
                    if let Some(place) = place.filter(|_| mark.here) {
                        shown.push(place.mark().into_element());
                    }
                    let tint = if mark.now {
                        tokens::found_now_tint
                    } else {
                        tokens::found_tint
                    };
                    shown.push(words.bg(tint).into_element());
                }
            });
            shown.push(text(piece.after).into_element());
        });
        shown
    }))
}

/// The strip, while it is open.
pub(super) fn strip(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let told = store.select(move |model| find::told(model, thread));
    let open = computed(move || told.with(Option::is_some));
    let told = computed(move || told.get().unwrap_or_default());
    when(open, move || open_strip(thread, told))
}

fn open_strip(thread: ThreadId, told: Memo<Told>) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let tell = move |message| store.dispatch(Message::Find(message));
    let step = move |by| tell(FindMessage::Stepped(thread, by));
    let close = move || tell(FindMessage::Closed(thread));

    // Bound, not heard by the field, as in the search of all threads.
    let focused = signal(false);
    effect(move || {
        if !focused.get() {
            return;
        }
        for (key, by) in [("down", 1), ("up", -1), ("shift+enter", -1)] {
            let options = KeyOptions {
                when: When::Always,
                repeat: true,
                for_focus: true,
                ..KeyOptions::default()
            };
            on_key_with(key, options, move |_| step(by));
        }
    });
    let query = computed(move || told.with(|told| told.query.clone()));
    let nothing = computed(move || told.with(|told| told.count == 0));
    let reach = store.find_field(thread);
    let typing = Typing::new(reach);
    let field = input()
        .element_ref(&reach)
        .label("Find in the thread")
        .value(query)
        .on_change(move |text: &str| tell(FindMessage::Changed(thread, text.to_owned())))
        .on_submit(move |_: &str| step(1))
        // It keeps the keyboard, to go on with.
        .submit_behavior(SubmitBehavior::Submit)
        .on_key_press(move |key: &str| {
            if key == "Escape" {
                close();
            }
        })
        .on_selection_change(move |to: &Selection| typing.selects(to))
        .on_focus(move || {
            typing.begins();
            focused.set(true);
        })
        .on_blur(move || {
            typing.ends();
            focused.set(false);
        })
        .placeholder("Find in the thread")
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().card))
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .text_size(px(TEXT_SIZE))
        .text_color(move || theme().foreground);
    let count = move || {
        told.with(|told| match (told.at, told.count) {
            _ if told.query.trim().is_empty() => SharedString::default(),
            (_, 0) => "Not found".into(),
            (Some(at), count) => format!("{at} of {count}").into(),
            (None, count) => format!("{count} found").into(),
        })
    };
    let cell = move |icon, label, press: Rc<dyn Fn()>| {
        chrome_button(icon, BAR_ICON_SIZE, label, Tone::Quiet, move || press())
            .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .border_l_1()
            .border_color(border)
    };
    let way = move |icon, label, by| cell(icon, label, Rc::new(move || step(by))).disabled(nothing);
    view()
        .w_full()
        .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(
            view()
                .w(px(mark_column()))
                .flex_shrink_0()
                .items_center()
                .child(
                    Icon::Search
                        .view(BAR_ICON_SIZE)
                        .text_color(tokens::text_faint),
                ),
        )
        .child(field)
        .child(
            caption(count, COUNT_SIZE)
                .flex_shrink_0()
                .px(px(PADDING))
                .tabular_nums()
                .text_color(move || theme().muted_foreground),
        )
        .child(way(Icon::ChevronUp, "Find the one before", -1))
        .child(way(Icon::ChevronDown, "Find the next one", 1))
        .child(cell(Icon::Close, "Close", Rc::new(close)))
}

/// What the way to what is found needs of the list of rows.
pub(super) struct List<B, R, A> {
    pub(super) reach: ElementRef,
    /// Puts the view this far past the start of a row.
    pub(super) bring_to: B,
    pub(super) row_at: R,
    /// When the user last put the view somewhere: this is as good as that.
    pub(super) put: Rc<Cell<Option<Instant>>>,
    /// Is told where the view is in the end.
    pub(super) arrived: A,
}

/// Brings the view to the one the user goes to, each time they do: to its row,
/// and then, once that is made, to the words in it.
pub(super) fn follow<B, R, A>(thread: ThreadId, list: List<B, R, A>)
where
    B: Fn(Row, f32) + Clone + 'static,
    R: Fn(u32) -> Option<Row> + Clone + 'static,
    A: Fn(Row, f32) + Clone + 'static,
{
    let Here { store, .. } = here();
    let Some(Place(place)) = use_context::<Place>() else {
        return;
    };
    let sent = store.select(move |model| find::sent_to(model, thread));
    // The list is made there, or near it.
    let made_there = Cell::new(begins_at(thread).is_some());
    effect(move || {
        let Some((entry, times)) = sent.get() else {
            return;
        };
        let List {
            reach,
            bring_to,
            row_at,
            put,
            arrived,
        } = &list;
        let (reach, put) = (*reach, put.clone());
        let (bring_to, row_at, arrived) = (bring_to.clone(), row_at.clone(), arrived.clone());
        // One that is in sight moves nothing: a list at its end goes on
        // following that.
        let mut moved = made_there.replace(false);
        // Sent elsewhere before it is there, this ends with the effect.
        spawn(async move {
            let (mut brought, mut revealed) = (false, false);
            // Where the view is by now.
            let mut is_at = None;
            for _ in 0..LOOKS {
                if moved {
                    put.set(Some(nsh_core::time::now()));
                }
                timer(LOOKS_APART).await;
                let (port, top) = (reach.measure(), reach.measure_scroll_position());
                let (Some(port), Some(top)) = (port.await, top.await) else {
                    continue;
                };
                is_at = row_at(top.index).map(|row| (row, top.offset.0));
                let height = port.frame.size.height.0;
                let Some(mark) = place.measure().await else {
                    if !brought {
                        put.set(Some(nsh_core::time::now()));
                        bring_to(Row::Entry(entry), -height * SHARE);
                        (brought, moved) = (true, true);
                    }
                    continue;
                };
                // What a box of its own scrolls comes into that box first.
                if !revealed {
                    // The middle both ways: the words are after the place.
                    let middle = RevealOptions::default()
                        .vertical(ScrollAlignment::Center)
                        .horizontal(ScrollAlignment::Center);
                    place.reveal(middle.animated(false));
                    revealed = true;
                    continue;
                }
                let at = mark.page.y.0 - port.page.y.0;
                if (EDGE..height - EDGE).contains(&at) {
                    break;
                }
                if let Some((row, offset)) = is_at {
                    put.set(Some(nsh_core::time::now()));
                    bring_to(row, offset + at - height * SHARE);
                    moved = true;
                }
            }
            if let Some((row, offset)) = is_at.filter(|_| moved) {
                arrived(row, offset);
            }
            store.dispatch(Message::Find(FindMessage::Arrived(thread, times)));
        });
    });
}

/// The entry the view begins at that is made while the user goes to one.
pub(super) fn begins_at(thread: ThreadId) -> Option<Row> {
    let Here { store, .. } = here();
    let sent = store.peek(|model| find::sent_to(model, thread));
    sent.map(|(entry, _)| Row::Entry(entry))
}
