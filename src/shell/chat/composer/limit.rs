//! What is told over the field of a thread that came to what it may cost
//! ([`spending`]): that it cost so much, which can be put away; or that it was
//! stopped for that, and the ways on.

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use crate::agent::Limits;
use crate::format;
use crate::model::spending::{self, Told};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::shell::parts::dismiss;
use crate::shell::{Here, here, phone};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{accent_button, button, strip};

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
                    let put_away = move || send(ThreadMessage::LimitPutAway(thread));
                    row().child(says(what)).child(dismiss(put_away))
                }
                Told::Reached { stop, raise } => {
                    let what = format!(
                        "Stopped at its spending limit of {}. Raise that to go on.",
                        format::amount(stop)
                    );
                    let raise = raise.map(|more| {
                        let says = format!("Raise to {}", format::amount(more));
                        accent_button(says, move || stop_at(Some(more)))
                    });
                    let none = button("No limit", move || stop_at(None));
                    if phone::is_drawn() {
                        // They share the width under what is said, as those of
                        // an approval do.
                        let half =
                            |cell: ButtonElement| cell.flex_1().min_w(px(0.0)).justify_center();
                        let raise =
                            raise.map(|raise| half(raise).border_r_1().border_color(border));
                        let cells = row()
                            .h(px(phone::CELL_HEIGHT + CHROME_BORDER_WIDTH))
                            .children(raise)
                            .child(half(none));
                        view()
                            .w_full()
                            .flex_shrink_0()
                            .child(row().bg(tokens::warning_tint).child(says(what)))
                            .child(cells)
                    } else {
                        row()
                            .bg(tokens::warning_tint)
                            .child(says(what))
                            .children(raise.map(cell))
                            .child(cell(none))
                    }
                }
            };
            Some(row.into_element())
        })
    })
}
