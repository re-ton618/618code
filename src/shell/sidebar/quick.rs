//! The two cells at the end of a thread's row that put it out of the way
//! without its menu: one settles it, one archives it. They are there only
//! while it rests.

use nsh_core::prelude::*;

use super::PADDING;
use crate::model::aside::{self, Message as AsideMessage};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::shell::Here;
use crate::ui::{Icon, Tone, chrome_button, hint};

/// A cell, square and in the row's corner.
const SIZE: f32 = 22.0;
const ICON_SIZE: f32 = 10.0;
/// What the text beside them leaves free, inside the row's padding.
pub(super) const ROOM: f32 = 2.0 * SIZE - PADDING + 4.0;

pub(super) fn cells(here: Here, id: ThreadId) -> View {
    // They go as a turn begins, so this is what the user sees of it.
    let seen = here.store.peek(|model| aside::seen(model, id));
    let cell = |icon, label, tone, message: fn(ThreadId, aside::Seen) -> Message| {
        chrome_button(icon, ICON_SIZE, label, tone, move || {
            here.dispatch(message(id, seen));
        })
        .tooltip(hint(label))
        .w(px(SIZE))
    };
    view()
        .absolute()
        .right(px(0.0))
        .bottom(px(0.0))
        .h(px(SIZE))
        .flex_row()
        .child(cell(Icon::Check, "Settle", Tone::Quiet, |id, seen| {
            Message::Aside(AsideMessage::Settled(id, seen))
        }))
        .child(cell(Icon::Close, "Archive", Tone::Danger, |id, _| {
            Message::Threads(ThreadMessage::Archived(id))
        }))
}
