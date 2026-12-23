//! A thread's tab: its conversation, or what an empty one offers, over its
//! composer.
//!
//! The view is made each time the tab is shown and goes as it is hidden or
//! moved: what is to stay is in the model ([`crate::model::chat`]).

pub(super) mod approval;
mod compact;
mod composer;
mod conversation;
mod empty;
mod entries;
mod menus;
mod prose;
mod row;
mod tools;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Here, here};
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
    /// It could not be told, and why.
    Lost(SharedString),
}

/// The body of the tab of `thread`.
pub(super) fn chat(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    provide_context(prose::parts());
    let shown = store.select(move |model| match model.threads.get(&thread) {
        Some(of) => match &of.known {
            Known::Whole if of.conversation.is_empty() => Body::Empty,
            Known::Whole => Body::Conversation,
            Known::Unread | Known::Reading => Body::Reading,
            Known::Lost(why) => Body::Lost(why.clone()),
        },
        None => Body::Empty,
    });
    effect(move || {
        untracked(|| store.dispatch(Message::Threads(ThreadMessage::Shown(thread))));
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let shown = shown.get();
            untracked(|| match shown {
                Body::Empty => empty::empty(thread).into_element(),
                Body::Conversation => conversation::conversation(thread).into_element(),
                Body::Reading => view()
                    .flex_1()
                    .child(strip("Opening the conversation\u{2026}"))
                    .into_element(),
                Body::Lost(why) => lost(thread, why).into_element(),
            })
        }))
        .children(composer::composer(thread))
}

/// A conversation OMP could not tell, and the way to ask it again.
fn lost(thread: ThreadId, why: SharedString) -> View {
    let Here { store, .. } = here();
    let again = move || store.dispatch(Message::Threads(ThreadMessage::ReadAgain(thread)));
    let border = move || theme().border;
    view()
        .flex_1()
        .child(
            warning_strip(format!("This conversation could not be opened. {why}"))
                .border_b_1()
                .border_color(border),
        )
        .child(
            view()
                .w_full()
                .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
                .flex_row()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(border)
                .child(
                    accent_button("Try again", again)
                        .border_r_1()
                        .border_color(border),
                ),
        )
}
