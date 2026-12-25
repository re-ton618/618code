//! Capri's tab: what she and the user said, a talk under its date, and under
//! it the cell that does what her key does. It reads as a thread's
//! conversation does.
//!
//! ```text
//! │ 24 DEC 2026, 14:32                            │  29
//! │ › What's up?                               4m │
//! │   All quiet. Two still cooking.               │
//! │ Talk to her              │ Forget all │ ⚙     │  39
//! ```

use std::time::Duration;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::chat::{failed, passed_on, plain_prose, spoken, users_words};
use super::parts::{BAR_CELL_WIDTH, BAR_HEIGHT, BAR_ICON_SIZE, live_square};
use super::{Here, here};
use crate::model::Message;
use crate::model::capri::talk::{Row, Words, is_hers};
use crate::model::capri::{self, Message as CapriMessage, Phase};
use crate::model::chrome::{Category, Message as ChromeMessage};
use crate::model::tabs::Kind;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_button, hint, pressable, section_title, strip, warning_strip};

const TEXT_SIZE: f32 = 12.0;
const MARK_GAP: f32 = 8.0;
/// "Forget all" and what it asks are as wide.
const FORGET_WIDTH: f32 = 88.0;
const ASKS: Duration = Duration::from_secs(4);
/// An entry nobody measured yet, and how near its end the list follows it.
const ESTIMATED_HEIGHT: f32 = 44.0;
const END_ROOM: f32 = 24.0;
const END_PADDING: f32 = 16.0;

pub(super) fn capri() -> impl IntoElement {
    let Here { store, .. } = here();
    let none = store.select(|model| model.capri.talk.is_empty());
    let trouble = store.select(|model| model.capri.trouble.clone());
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(
            when(none, || {
                view().flex_1().child(strip(
                    "Nothing was said yet. What you two say is kept here.",
                ))
            })
            .otherwise(talk),
        )
        .child(dynamic(move || {
            trouble.get().map(|why| {
                warning_strip(why)
                    .border_t_1()
                    .border_color(move || theme().border)
            })
        }))
        .child(bar(none))
}

/// All that was said, the last of it last. It begins where it was left.
fn talk() -> View {
    let Here { store, .. } = here();
    let numbers = store.select(|model| model.capri.talk.numbers());
    let top = move || store.peek(|model| model.capri.talk.top);
    let reach = element_ref();
    // What the user asks is seen, wherever the list was.
    effect(move || {
        numbers.get();
        if top().is_none() {
            reach.scroll_to_end(false);
        }
    });
    let scrolled = move |top| store.dispatch(Message::Capri(CapriMessage::Scrolled(top)));
    let rows = list(
        move || numbers.with(ExactSizeIterator::len),
        move |at| {
            let row = store.select(move |model| {
                let talk = &model.capri.talk;
                talk.row(talk.numbers().start + at.index() as u32)
            });
            dynamic(move || row.get().map(|row| untracked(|| entry(row))))
        },
    )
    .element_ref(&reach)
    .key_at(move |at| numbers.with(|numbers| numbers.start + at as u32))
    .estimated_item_size(px(ESTIMATED_HEIGHT))
    .follow_end(px(END_ROOM))
    .content_padding_bottom(px(END_PADDING))
    .on_scroll(move |event: &ScrollEvent| {
        let under = event.content_size.height.0 - event.size.height.0 - event.offset.y.0;
        if under <= END_ROOM {
            scrolled(None);
            return;
        }
        spawn(async move {
            if let Some(position) = reach.measure_scroll_position().await {
                let first = numbers.with_untracked(|numbers| numbers.start);
                scrolled(Some(first + position.index));
            }
        });
    })
    .label("Talk with Capri")
    .flex_1()
    .min_h(px(0.0));
    let rows = match top() {
        Some(top) => {
            let first = numbers.with_untracked(|numbers| numbers.start);
            rows.initial_scroll_index(top.saturating_sub(first) as usize)
        }
        None => rows.initial_scroll_at_end(),
    };
    view().flex_1().min_h(px(0.0)).child(rows)
}

/// An entry, under the date where a talk begins with it. What she says owns
/// no line, as prose does not: what follows it owns the one over it.
fn entry(of: Row) -> View {
    let Here { store, .. } = here();
    let at = of.entry.at;
    let hers = is_hers(&of.entry.words);
    let words = match of.entry.words {
        Words::Asked(words) => {
            let files = computed(Vec::new);
            users_words(spoken(words), files, move || at)
        }
        Words::Said(words) | Words::Checks(words) => plain_prose(words),
        Words::Failed(why) | Words::Dropped(why) => failed(why),
        Words::Told { to, words, went } => passed_on(to, words, went),
    };
    view()
        .w_full()
        .when(of.after_hers && (of.begins || !hers), |row| {
            row.border_t_1().border_color(move || theme().border)
        })
        .when(of.begins, |row| row.child(section_title(store.date(at))))
        .child(words)
}

fn bar(none: Memo<bool>) -> View {
    let here = here();
    let border = move || theme().border;
    let on = here.store.select(|model| model.settings.capri.on);
    let settings = move || {
        here.dispatch(Message::Chrome(ChromeMessage::CategoryPressed(
            Category::Capri,
        )));
        here.show(Kind::Settings);
    };
    view()
        .w_full()
        // The line under it is its pane's.
        .h(px(BAR_HEIGHT - CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(border)
        .child(when(on, || press().into_element()).otherwise(move || {
            wide("Capri is off. Turn her on in the settings", None, settings).into_element()
        }))
        .child(when(move || !none.get(), forget))
        .child(
            chrome_button(
                Icon::Settings,
                BAR_ICON_SIZE,
                "Capri's settings",
                Tone::Quiet,
                settings,
            )
            .w(px(BAR_CELL_WIDTH))
            .border_l_1()
            .border_color(border)
            .tooltip(hint("Her model and key")),
        )
}

/// What she does now, which a press does the next thing to.
fn press() -> impl IntoElement {
    let Here { store, .. } = here();
    let phase = store.select(capri::phase);
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .child(dynamic(move || {
            let phase = phase.get();
            let (label, message) = match phase {
                None => ("Talk to her", CapriMessage::Pressed),
                Some(Phase::Opening) => ("Opening the microphone\u{2026}", CapriMessage::Hushed),
                Some(Phase::Listening) => ("Listening. Press to send", CapriMessage::Pressed),
                Some(Phase::Thinking) => ("Thinking. Press to stop", CapriMessage::Hushed),
                Some(Phase::Speaking) => ("Talking. Press to stop", CapriMessage::Hushed),
                Some(Phase::Telling) => {
                    ("About to send it. Press to stop it", CapriMessage::Hushed)
                }
            };
            let send = move || store.dispatch(Message::Capri(message.clone()));
            untracked(|| wide(label, phase, send))
        }))
}

/// The cell that takes the bar's room, marked while something goes on.
fn wide(label: &'static str, phase: Option<Phase>, on_press: impl Fn() + 'static) -> ButtonElement {
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(MARK_GAP))
        .when(phase.is_some(), |cell| cell.bg(tokens::chosen_tint));
    pressable!(cell, background)
        .accessibility_label(label)
        .on_press(on_press)
        .children(phase.map(|_| live_square()))
        .child(
            text(label)
                .text_size(px(TEXT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(move || theme().primary),
        )
}

/// Erases all that was said. The first press only asks: the second one means
/// it, and a pointer that leaves does not, nor does waiting.
fn forget() -> View {
    let Here { store, .. } = here();
    let asks = signal(false);
    let press = move || {
        if asks.get_untracked() {
            store.dispatch(Message::Capri(CapriMessage::Forgotten));
        } else {
            asks.set(true);
            set_timeout(ASKS, move || asks.set(false));
        }
    };
    let cell = button()
        .group()
        .w_full()
        .h_full()
        .items_center()
        .justify_center();
    view()
        .w(px(FORGET_WIDTH))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(move || theme().border)
        .on_mouse_leave(move |_: &MouseEvent| asks.set(false))
        .child(
            pressable!(cell, background)
                .accessibility_label("Forget all")
                .tooltip(hint("Erase all that you two said"))
                .on_press(press)
                .child(
                    text(move || {
                        if asks.get() {
                            "Forget all?"
                        } else {
                            "Forget all"
                        }
                    })
                    .text_size(px(TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || {
                        if asks.get() {
                            theme().destructive
                        } else {
                            theme().muted_foreground
                        }
                    }),
                ),
        )
}
