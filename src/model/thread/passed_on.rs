//! The messages that Capri passed on to a thread ([`crate::model::capri`]).
//! The conversation marks them; the agent has them like any other of the
//! user's, so the app keeps which they were.

use nsh_core::prelude::SharedString;

use super::Thread;
use crate::agent::Millis;
use crate::model::conversation::EntryKind;

/// How much earlier than the app an agent may have it that one was said.
const EARLIER: Millis = 2 * 60_000;

/// Whether the message, said at `at`, is one of those that were passed on:
/// the first one of the same words, which is not another's then.
pub(super) fn take(passed_on: &mut Vec<(Millis, SharedString)>, at: Millis, text: &str) -> bool {
    let is = |(said, words): &(Millis, SharedString)| {
        words.trim() == text.trim() && at >= said - EARLIER
    };
    let found = passed_on.iter().position(is);
    found.map(|found| passed_on.remove(found)).is_some()
}

impl Thread {
    /// Those that were said and those on their way into the turn, which the
    /// agent may have by the next run.
    pub(in crate::model) fn all_passed_on(&self) -> impl Iterator<Item = (Millis, SharedString)> {
        let steered = self.steered.iter();
        let hers = steered.filter(|of| of.message.draft.through_capri);
        let on_their_way = hers.map(|of| (of.at, of.message.draft.message()));
        self.passed_on.iter().cloned().chain(on_their_way)
    }

    /// The message that was said last came through her.
    pub(in crate::model) fn came_through_capri(&mut self) {
        if let Some((_, entry)) = self.conversation.last()
            && let EntryKind::User { text, .. } = &entry.kind
        {
            self.passed_on.push((entry.at, text.clone()));
            self.mark_passed_on();
        }
    }

    pub(super) fn mark_passed_on(&mut self) {
        if let Some(entry) = self.conversation.edit_last(EntryKind::is_users)
            && let EntryKind::User { through_capri, .. } = &mut entry.kind
        {
            *through_capri = true;
        }
    }

    /// Whether a message of hers is still to be said.
    pub(in crate::model) fn has_one_of_hers_waiting(&self) -> bool {
        let steered = self.steered.iter().filter(|of| !of.taken_back);
        let mut waiting = steered.map(|of| &of.message).chain(&self.queue);
        waiting.any(|message| message.draft.through_capri)
    }

    /// Whether one is, or the turn it is a part of goes on.
    pub(in crate::model) fn has_one_of_hers(&self) -> bool {
        self.has_one_of_hers_waiting()
            || self.status.in_turn() && {
                let entries = self.conversation.iter().rev().map(|(_, entry)| &entry.kind);
                let mut turn = entries.take_while(|of| !matches!(of, EntryKind::TurnEnd { .. }));
                turn.any(|of| {
                    matches!(
                        of,
                        EntryKind::User {
                            through_capri: true,
                            ..
                        }
                    )
                })
            }
    }
}
