//! The page of a phone that knows no computer: what this is, where the code is
//! to be found on the computer, and the ways to give it to the app.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::bar::{bar, title};
use super::rows::{note, section, warning, wide};
use super::{CELL_HEIGHT, PADDING, TEXT_SIZE};
use crate::model::Message;
use crate::model::computer::{Message as ComputerMessage, Pairing};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{accent_button, edged, selection};
use crate::{TITLE, device};

const WORDS_SIZE: f32 = 16.0;
const WORDS_LINE_HEIGHT: f32 = 1.5;
const WORDS_PADDING_Y: f32 = 20.0;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let pairing = store.select(|model| {
        let computer = model.computer.as_ref();
        computer.map(|of| of.pairing.clone()).unwrap_or_default()
    });
    // Why there was nothing to scan with.
    let unscanned = signal(None::<SharedString>);
    let give = move |code: String| {
        unscanned.set(None);
        store.dispatch(Message::Computer(ComputerMessage::CodeGiven(code)));
    };
    let scan = move || {
        spawn(async move {
            match device::scan().await {
                Ok(Some(code)) => give(code),
                Ok(None) => {}
                Err(why) => unscanned.set(Some(why.into())),
            }
        });
    };
    let trouble = move || match pairing.get() {
        Pairing::Trying => None,
        Pairing::None | Pairing::Asked(_) => unscanned.get(),
        Pairing::Failed(why) => unscanned.get().or(Some(why)),
    };
    let tries = computed(move || pairing.get() == Pairing::Trying);
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar().child(title(TITLE)))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .keyboard_taps(KeyboardTaps::Handled)
                .child(dynamic(move || {
                    let why = trouble()?;
                    Some(untracked(|| warning(why).into_element()))
                }))
                .child(when(tries, || note("Pairing with your computer\u{2026}")))
                .child(words(
                    "This app drives 618code on your computer, where your agents work. From here \
                     you read what they do, answer them and begin new threads.",
                ))
                .child(section("Pair with your computer"))
                .child(note(
                    "Press the phone at the top right of 618code on your computer. It shows a \
                     code for this phone to scan.",
                ))
                .child(section("Or paste the code"))
                .child(paste(give)),
        )
        .child(when(
            move || device::can_scan() && !tries.get(),
            move || wide(None, "Scan the code", scan),
        ))
}

pub(super) fn words(says: impl Into<SharedString>) -> View {
    let says: SharedString = says.into();
    view()
        .w_full()
        .px(px(PADDING))
        .py(px(WORDS_PADDING_Y))
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            text(says)
                .text_size(px(WORDS_SIZE))
                .line_height(nsh_core::LineHeight::Multiple(WORDS_LINE_HEIGHT)),
        )
}

/// The field for a code that came another way, and the cell that takes it.
fn paste(give: impl Fn(String) + Copy + 'static) -> View {
    let typed = signal(String::new());
    let take = move || {
        let code = typed.get_untracked().trim().to_owned();
        if !code.is_empty() {
            dismiss_keyboard();
            give(code);
        }
    };
    let there = computed(move || typed.with(|typed| !typed.trim().is_empty()));
    view()
        .w_full()
        .min_h(px(CELL_HEIGHT))
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            input()
                .label("Code")
                .value(typed)
                .on_change(move |text: &str| typed.set(text.to_owned()))
                .on_submit(move |_: &str| take())
                .auto_correct(false)
                .placeholder("Paste it here")
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().popover))
                .flex_1()
                .min_w(px(0.0))
                .px(px(PADDING))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
        .child(when(there, move || edged(accent_button("Pair", take))))
}
