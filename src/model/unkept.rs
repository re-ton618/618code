//! What the user is told while what changes cannot be kept for the next run:
//! the storage is full, or a long text has no file
//! ([`crate::storage`]). It is said until it is not so any more, or is put
//! away; another reason is said again.

use nsh_core::prelude::SharedString;

use super::{Model, Outcome, Reach};

#[derive(Debug, Default)]
pub(crate) struct State {
    why: Option<SharedString>,
    put_away: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// What came of the last save: why something is not kept, if it is not.
    Saved(Option<SharedString>),
    /// The user read it.
    PutAway,
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let state = &mut model.unkept;
    match message {
        Message::Saved(why) if why == state.why => return Reach::Nothing.into(),
        Message::Saved(why) => {
            *state = State {
                why,
                put_away: false,
            }
        }
        Message::PutAway => state.put_away = true,
    }
    Reach::Model.into()
}

/// What is to be said of it.
pub(crate) fn told(model: &Model) -> Option<SharedString> {
    let State { why, put_away } = &model.unkept;
    why.clone().filter(|_| !put_away)
}
