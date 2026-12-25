//! Noting how the folders are as turns begin and end, off the UI's thread
//! ([`crate::git::noted`]). When, is the model's to say
//! ([`crate::model::last_turn`]).

use std::path::Path;
use std::time::Duration;

use nsh_core::prelude::*;

use super::Store;
use crate::files::NOWHERE;
use crate::git::noted::{self, Place};
use crate::model::Message;
use crate::model::last_turn::{self, Message as TurnMessage, Note};

/// How long what an agent ran has to end, once it was stopped.
const SETTLES: Duration = Duration::from_millis(500);
/// How old a place is that nothing knows of before it goes: another 618code
/// may have begun one a moment ago.
const LEFT_BEHIND: Duration = Duration::from_hours(24);

impl Store {
    pub(super) fn note_turn(&self, note: Note) {
        let store = *self;
        let within = self.noted_in.get();
        spawn(async move {
            if note.settles {
                timer(SETTLES).await;
            }
            let Note {
                thread,
                number,
                place,
                folder,
                before,
                ..
            } = note;
            let at = within.map(|within| Place::new(&within, &place));
            let noted = blocking(move || {
                let at = at.ok_or(NOWHERE)?;
                if before.is_none() {
                    at.make()?;
                }
                at.note(Path::new(folder.as_str()), before.as_deref())
            });
            let noted = match noted.await {
                Ok(noted) => noted.map(SharedString::from),
                // A fault of the app's.
                Err(error) => Err(format!("It could not be noted: {error}.").into()),
            };
            store.dispatch(Message::LastTurn(TurnMessage::Noted {
                thread,
                number,
                place,
                noted,
            }));
        });
    }

    pub(super) fn forget_turn(&self, place: &str) {
        if let Some(within) = self.noted_in.get() {
            let place = Place::new(&within, place);
            drop(blocking(move || place.forget()));
        }
    }

    /// Deletes what earlier runs left behind.
    pub(super) fn tidy_turns(&self) {
        if let Some(within) = self.noted_in.get() {
            let used = self.peek(last_turn::places);
            drop(blocking(move || noted::tidy(&within, &used, LEFT_BEHIND)));
        }
    }
}
