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

use nsh_core::prelude::*;

use super::{Here, here};
use crate::model::ThreadId;

/// The body of the tab of `thread`.
pub(super) fn chat(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    provide_context(prose::parts());
    // Drawn anew after a reset of the demo data: the entries are others,
    // though their places are the same.
    let shown = store.select(move |model| {
        let thread = model.threads.get(&thread);
        let begun = thread.is_some_and(|thread| !thread.conversation.is_empty());
        (begun, model.resets)
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let (begun, _) = shown.get();
            untracked(|| {
                if begun {
                    conversation::conversation(thread).into_element()
                } else {
                    empty::empty(thread).into_element()
                }
            })
        }))
        .children(composer::composer(thread))
}
