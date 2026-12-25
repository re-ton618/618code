//! The cell that tells what Capri does, while she does something: that she
//! listens, thinks or talks, or is about to pass a message on. Pressed, she is
//! done listening, or quiet.

use nsh_core::prelude::*;

use super::Side;
use crate::model::capri::{Message as CapriMessage, Phase};
use crate::model::{Message, terminals};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, hint};

pub(super) fn capri(side: Side, phase: Memo<Option<Phase>>) -> impl IntoElement {
    let Here { store, window } = here();
    // A terminal keeps the keyboard as this is pressed.
    let is_free = store.select(move |model| terminals::shown(model, window).is_none());
    dynamic(move || {
        let (icon, label, says, message) = match phase.get()? {
            Phase::Opening => (
                Icon::Microphone,
                "Capri is about to listen",
                "The microphone is about to open for Capri. Press to stop",
                CapriMessage::Hushed,
            ),
            Phase::Listening => (
                Icon::Microphone,
                "Capri is listening",
                "Capri is listening. Press to send",
                CapriMessage::Pressed,
            ),
            Phase::Thinking => (
                Icon::Thinking,
                "Capri is thinking",
                "Capri is thinking. Press to stop",
                CapriMessage::Hushed,
            ),
            Phase::Speaking => (
                Icon::Speaker,
                "Capri is talking",
                "Capri is talking. Press to stop",
                CapriMessage::Hushed,
            ),
            Phase::Telling => (
                Icon::Send,
                "Capri is about to send your message",
                "Capri sends your message once she has said it. Press to stop it",
                CapriMessage::Hushed,
            ),
        };
        let press = move || store.dispatch(Message::Capri(message.clone()));
        let cell = chrome_button(icon, BAR_ICON_SIZE, label, Tone::Accent, press);
        let cell = cell
            .focusable(is_free)
            .w(px(BAR_CELL_WIDTH))
            .bg(tokens::chosen_tint)
            .tooltip(hint(says));
        Some(side.edge(cell))
    })
}
