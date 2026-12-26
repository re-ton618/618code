//! A thread's tab: its conversation, or what an empty one offers, over its
//! composer. That of an agent another one handed work to has the same
//! conversation, in a frame of its own ([`subagent`]).
//!
//! The view is made each time the tab is shown and goes as it is hidden or
//! moved: what is to stay is in the model ([`crate::model::chat`]).
//!
//! A phone has a page of its own around the same conversation ([`said`]):
//! `shell/phone/thread.rs`.

pub(super) mod approval;
mod compact;
pub(super) mod composer;
mod conversation;
mod copy;
mod empty;
mod entries;
mod find;
mod links;
mod local;
pub(super) mod menus;
mod passed_on;
mod picture;
mod prose;
mod row;
mod side_question;
mod subagent;
mod tools;
mod turn;

pub(super) use copy::{bar_text_cell, copier, copy_path_cell};
pub(super) use entries::{spoken, users_words};
pub(super) use passed_on::passed_on;
pub(super) use prose::{code_line_height, code_text_size, news_prose, plain_prose};
pub(super) use row::MONO;
pub(super) use tools::{change_tint, sign, sign_color};
pub(super) use turn::failed;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Here, here, phone};
use crate::model::thread::Known;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{ROW_HEIGHT, accent_button, strip, warning_strip};

/// What a thread's tab has over its composer.
#[derive(Debug, Clone, PartialEq)]
enum Body {
    Empty,
    Conversation,
    /// What was said before is on its way.
    Reading,
    /// It will be once the computer is there.
    Away,
    /// It could not be told, and why.
    Lost(SharedString),
}

/// The body of the tab of `thread`.
pub(super) fn chat(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    // Whose it is never changes.
    let (handed, side) = store.peek(|model| {
        let of = model.threads.get(&thread);
        let side = of.is_some_and(|of| of.is_side_questions());
        (!side && of.is_some_and(|of| of.parent.is_some()), side)
    });
    let (over, under) = if side {
        let [header, field] = side_question::frame(thread);
        (Some(header), vec![field])
    } else if handed {
        let [header, field] = subagent::frame(thread);
        (Some(header), vec![field])
    } else {
        (None, composer::composer(thread).into())
    };

    let nothing = move || {
        if handed {
            nothing_said()
        } else if side {
            side_question::empty()
        } else {
            empty::empty(thread).into_element()
        }
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .children(over)
        .child(find::strip(thread))
        .child(said(thread, !handed, nothing))
        .child(approval::of_folder(thread))
        .children(under)
}

/// The page of a conversation that shows none, and what it `says` instead.
fn only(says: &'static str) -> AnyElement {
    view().flex_1().child(strip(says)).into_element()
}

pub(super) fn nothing_said() -> AnyElement {
    only("Nothing said yet.")
}

/// What was said in `thread`, once that is there, or `nothing`. Where it could
/// not be told it can be asked for `again`.
pub(super) fn said(
    thread: ThreadId,
    again: bool,
    nothing: impl Fn() -> AnyElement + 'static,
) -> impl IntoElement {
    let Here { store, .. } = here();
    provide_context(prose::parts());
    provide_context(find::Place::new());
    let shown = store.select(move |model| match model.threads.get(&thread) {
        Some(of) => match &of.known {
            Known::Whole if of.conversation.is_empty() => Body::Empty,
            Known::Whole => Body::Conversation,
            // It is not on this phone, and nobody tells it.
            Known::Unread | Known::Reading if phone::is_away(model) => Body::Away,
            Known::Unread | Known::Reading => Body::Reading,
            Known::Lost(why) => Body::Lost(why.clone()),
        },
        None => Body::Empty,
    });
    effect(move || {
        untracked(|| store.dispatch(Message::Threads(ThreadMessage::Shown(thread))));
    });
    dynamic(move || {
        let shown = shown.get();
        untracked(|| match shown {
            Body::Empty => nothing(),
            Body::Conversation => conversation::conversation(thread).into_element(),
            Body::Reading => only("Opening the conversation\u{2026}"),
            Body::Away => only(
                "You did not open this on this phone yet. It shows once your computer is back.",
            ),
            Body::Lost(why) => lost(thread, why, again).into_element(),
        })
    })
}

/// A conversation its agent could not tell, and the way to ask it `again`, where
/// that may help.
fn lost(thread: ThreadId, why: SharedString, again: bool) -> View {
    let Here { store, .. } = here();
    let ask = move || store.dispatch(Message::Threads(ThreadMessage::ReadAgain(thread)));
    let border = move || theme().border;
    view()
        .flex_1()
        .child(
            warning_strip(format!("This conversation could not be opened. {why}"))
                .border_b_1()
                .border_color(border),
        )
        .when(again, |body| {
            body.child(
                view()
                    .w_full()
                    .h(px(
                        phone::size(ROW_HEIGHT, phone::CELL_HEIGHT) + CHROME_BORDER_WIDTH
                    ))
                    .flex_row()
                    .bg(move || theme().card)
                    .border_b_1()
                    .border_color(border)
                    .child(
                        accent_button("Try again", ask)
                            .border_r_1()
                            .border_color(border),
                    ),
            )
        })
}
