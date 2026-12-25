//! What is told over the field of a thread that came to what it may cost
//! ([`spending`]): that it cost so much, which can be put away; or that it was
//! stopped for that, and the ways on.

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use super::strips::REMOVE_ICON_SIZE;
use crate::agent::Limits;
use crate::format;
use crate::model::spending::{self, Told};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::shell::parts::BAR_CELL_WIDTH;
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, accent_button, chrome_button, chrome_text_button, hint, strip};

pub(super) fn limit(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let send = move |message| store.dispatch(Message::Threads(message));
    let told = store.select(move |model| spending::told(model, thread));
    // The other limit stays.
    let stop_at = move |stop| {
        let limits = store.peek(|model| spending::limits(model, thread));
        let limits = Limits {
            stop,
            ..limits.unwrap_or_default()
        };
        send(ThreadMessage::LimitsChosen(thread, limits));
    };
    let border = move || theme().border;
    let row = move || {
        view()
            .w_full()
            .flex_shrink_0()
            .flex_row()
            .border_b_1()
            .border_color(border)
    };
    let says = |what: String| strip(what).flex_1().min_w(px(0.0));
    // A row as tall as its text has no height for a cell to be all of: they
    // stretch to it.
    let cell = move |cell: ButtonElement| {
        cell.h(Length::Auto)
            .self_stretch()
            .border_l_1()
            .border_color(border)
    };
    dynamic(move || {
        let told = told.get();
        untracked(|| {
            let row = match told? {
                Told::Near { warn, stop } => {
                    let warn = format::amount(warn);
                    let what = match stop {
                        Some(stop) => format!(
                            "This thread cost over {warn}. It stops at {}.",
                            format::amount(stop)
                        ),
                        None => format!("This thread cost over {warn}."),
                    };
                    let close = chrome_button(
                        Icon::Close,
                        REMOVE_ICON_SIZE,
                        "Dismiss",
                        Tone::Quiet,
                        move || send(ThreadMessage::LimitPutAway(thread)),
                    );
                    let close = close.w(px(BAR_CELL_WIDTH)).tooltip(hint("Dismiss"));
                    row().child(says(what)).child(cell(close))
                }
                Told::Reached { stop, raise } => {
                    let what = format!(
                        "Stopped at its spending limit of {}. Raise that to go on.",
                        format::amount(stop)
                    );
                    row()
                        .bg(tokens::warning_tint)
                        .child(says(what))
                        .children(raise.map(|more| {
                            let says = format!("Raise to {}", format::amount(more));
                            cell(accent_button(says, move || stop_at(Some(more))))
                        }))
                        .child(cell(chrome_text_button("No limit", move || stop_at(None))))
                }
            };
            Some(row.into_element())
        })
    })
}
