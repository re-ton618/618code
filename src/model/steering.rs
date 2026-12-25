//! Messages for a thread that works: they go into the turn that runs (they
//! steer it), or wait for its end (they are queued). Settings says which
//! ([`Sending`]), and each message can go the other way.
//!
//! A message that steers is on its way until the agent tells what became of
//! it. It took it ([`crate::agent::Event::Steered`]): that is where it stands
//! in the conversation. Or it did not: then it waits for the end of the turn
//! like one that was queued. So a turn that is to stop while one is on its way
//! ends only as the agent told of all of them ([`Thread::stopping`]): what it
//! did not take goes back to the message box, and nothing is there twice.
//!
//! Queued are, whatever was asked for: a message after another model, effort
//! or permission was chosen, as the turn goes on with what it has; a command,
//! as the agent carries it out itself; and all of an agent that cannot be
//! steered.

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::commands::{self, Does};
use super::pasted::Paste;
use super::settings::Sending;
use super::thread::{Draft, Known, Queued, Status, Thread};
use super::threads::order;
use super::{Effect, Millis, Model, ThreadId, select};
use crate::agent::{Ability, Command, Past, SKILLS, SteerId, command_in};
use crate::agents::{AN_IMAGE, with_files};

/// What is between two messages that are typed again, as one.
pub(super) const BETWEEN: &str = "\n\n";
/// How far the agent's word of when a message came may be before the app's of
/// when it was sent, in milliseconds.
const CLOCKS: Millis = 1_000;

/// Which way a message to a thread that works is to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// The one Settings has.
    Set,
    Other,
}

/// A message that is on its way into the turn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Steered {
    pub(crate) message: Queued,
    /// When it was sent, and since when the agent may have it, by the system's
    /// clock as that was then ([`super::clock`]).
    pub(super) at: Millis,
    pub(super) told_at: Millis,
    /// The user does not want it any more. The agent may have it by now.
    pub(crate) taken_back: bool,
    /// The agent did not take it, and the turn is to stop.
    refused: bool,
}

impl Steered {
    /// One that a phone was told of.
    pub(super) fn told(taken_back: bool, message: Queued) -> Self {
        Self {
            message,
            at: 0,
            told_at: 0,
            taken_back,
            refused: false,
        }
    }
}

/// One of the last run of the app that is in the draft of this one, as it was
/// not known whether the agent had it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct TypedAgain {
    /// When it was sent.
    at: Millis,
    /// As it was typed, with the marks of its pastes.
    text: String,
    files: Vec<String>,
    /// Those that are folded in it, each with its mark.
    #[serde(default)]
    pastes: Vec<(char, String)>,
}

impl TypedAgain {
    fn new(at: Millis, draft: &Draft) -> Self {
        Self {
            at,
            text: draft.text.clone(),
            files: draft.files.iter().map(ToString::to_string).collect(),
            pastes: draft.kept_pastes(),
        }
    }

    /// The texts of the user's in it.
    pub(super) fn texts(&mut self) -> impl Iterator<Item = &mut String> {
        let pastes = self.pastes.iter_mut().map(|(_, text)| text);
        [&mut self.text].into_iter().chain(pastes)
    }

    /// What the agent was sent.
    fn message(&self) -> SharedString {
        let pastes = self.pastes.iter();
        let pastes = pastes.map(|(mark, of)| Paste::new(*mark, of.clone().into()));
        let draft = Draft {
            text: self.text.clone(),
            pastes: pastes.collect(),
            ..Draft::default()
        };
        draft.message()
    }

    /// The same by a clock that is `by` ahead.
    pub(super) fn moved(&self, by: Millis) -> Self {
        Self {
            at: self.at + by,
            ..self.clone()
        }
    }

    /// Which of the `prompts` is the `message` that this is: the first that was
    /// said after it was sent, with its files as the agent is given them. `typed`
    /// are those that went to the model in other words.
    fn found_in(
        &self,
        message: &str,
        prompts: &[(Millis, &str)],
        typed: &BTreeMap<Millis, SharedString>,
    ) -> Option<usize> {
        let mut sent = with_files(message, &self.files);
        if sent.is_empty() {
            sent = AN_IMAGE.to_owned();
        }
        prompts.iter().position(|(at, text)| {
            let same = match typed.get(at) {
                Some(typed) => **typed == *message,
                None => *text == sent,
            };
            same && *at >= self.at - CLOCKS
        })
    }
}

impl Thread {
    /// What is on its way, and what began the turn, as it is kept for the next
    /// run.
    pub(super) fn on_its_way(&self) -> Vec<TypedAgain> {
        let began = self.began_with.iter();
        let began = began.map(|(at, draft)| TypedAgain::new(*at, draft));
        let steered = self.steered.iter().filter(|of| !of.taken_back);
        let steered = steered.map(|of| TypedAgain::new(of.told_at, &of.message.draft));
        let before = self.typed_again.iter().cloned();
        before.chain(began).chain(steered).collect()
    }

    /// What was typed again and is in the `past` goes from the draft, where it
    /// still stands there as it was, or from what was sent of that since. Each
    /// message there answers for one alone: in doubt one stays, as twice is
    /// better than gone.
    pub(super) fn forget_taken(&mut self, past: &[Past]) {
        let prompts = past.iter().filter_map(|of| match of {
            Past::Prompt { at, text } => Some((*at, text.as_str())),
            _ => None,
        });
        let mut prompts: Vec<_> = prompts.collect();
        for of in std::mem::take(&mut self.typed_again) {
            let message = of.message();
            if let Some(found) = of.found_in(&message, &prompts, &self.typed) {
                prompts.remove(found);
                // What Capri was told since is no part of what was typed.
                let queued = self.queue.iter_mut().map(|of| &mut of.draft);
                let queued = queued.filter(|draft| !draft.through_capri);
                let mut drafts = queued.chain([&mut self.desk.draft]);
                drafts.any(|draft| draft.take_out(&message, &of.files));
            }
        }
        self.queue.retain(|of| !of.draft.is_empty());
    }

    /// Sends the message into the turn.
    fn steer(&mut self, now: Millis, message: Queued) -> Effect {
        let command = Command::Steer {
            message: SteerId(message.id),
            text: message.draft.message(),
            files: message.draft.files.clone(),
        };
        self.steered.push(Steered {
            message,
            at: now,
            told_at: now,
            taken_back: false,
            refused: false,
        });
        order(self.id, command)
    }

    /// All that would be gone with the app, as it is typed or was sent.
    pub(super) fn unsent(&self) -> Draft {
        let steered = self.steered.iter().filter(|of| !of.taken_back);
        let steered = steered.map(|of| &of.message);
        let waiting = self.returned.iter().chain(steered).chain(&self.queue);
        let waiting = waiting.map(|message| &message.draft);
        let began = self.began_with.iter().map(|(_, draft)| draft);
        let unsent = self.not_taken.iter().chain(began).chain(waiting).cloned();
        Draft::join(unsent, self.desk.draft.clone())
    }

    /// The agent took the message: it is said now. Whether there was one.
    pub(super) fn steered(&mut self, now: Millis, id: SteerId) -> bool {
        let is = |of: &mut Steered| of.message.id == id.0;
        let Some(taken) = self.steered.extract_if(.., is).next() else {
            return false;
        };
        // The agent wrote this one down by now, and the others only after it.
        for of in &mut self.steered {
            of.told_at = of.told_at.max(now + CLOCKS);
        }
        let Draft { files, .. } = &taken.message.draft;
        let (text, files) = (taken.message.draft.message(), files.clone());
        if self.status.in_turn() {
            self.close_text(now);
            self.said_meanwhile(taken.at, text, files);
        } else {
            // The turn ended just before.
            self.prompted(taken.at, text, files);
        }
        if taken.message.draft.through_capri {
            self.came_through_capri();
        }
        self.changed_at = now;
        true
    }

    /// The agent did not take the message, and will not: it waits for the end
    /// of the turn, among the others as they were sent.
    pub(super) fn not_steered(&mut self, id: SteerId) {
        let Some(at) = self.steered.iter().position(|of| of.message.id == id.0) else {
            return;
        };
        if self.stopping && !self.steered[at].taken_back {
            self.steered[at].refused = true;
            return;
        }
        let of = self.steered.remove(at);
        if !of.taken_back {
            let after = self.queue.partition_point(|queued| queued.id < id.0);
            self.queue.insert(after, of.message);
        }
    }

    /// Whether the agent told what became of all that was on its way, where
    /// the turn was to stop and did: what it did not take is typed again.
    pub(super) fn stopped(&mut self) -> bool {
        let settled = self.stopping
            && !self.status.in_turn()
            && self.steered.iter().all(|message| message.refused);
        if settled {
            self.stopping = false;
            self.type_again();
        }
        settled
    }
}

impl Model {
    /// Whether a message goes into the turn of the thread, if it goes this
    /// way.
    pub(super) fn steers(&self, id: ThreadId, draft: &Draft, way: Way) -> bool {
        let steer = (self.settings.sending == Sending::Steer) == (way == Way::Set);
        steer && can_steer(self, id) && !is_command(draft)
    }

    pub(super) fn steer(&mut self, now: Millis, id: ThreadId, draft: Draft) -> Vec<Effect> {
        let Some(thread) = self.threads.get_mut(&id) else {
            return Vec::new();
        };
        let message = thread.number(draft);
        vec![thread.steer(now, message)]
    }

    /// A message that was queued goes into the turn after all.
    pub(super) fn steer_queued(&mut self, now: Millis, id: ThreadId, number: u32) -> Vec<Effect> {
        let can = can_steer(self, id);
        let Some(thread) = self.threads.get_mut(&id).filter(|_| can) else {
            return Vec::new();
        };
        let is = |of: &mut Queued| of.id == number && !is_command(&of.draft);
        let message = thread.queue.extract_if(.., is).next();
        message
            .map(|message| thread.steer(now, message))
            .into_iter()
            .collect()
    }

    /// The message is not to go into the turn, if it is not in it yet.
    pub(super) fn take_back(&mut self, id: ThreadId, number: u32) -> Vec<Effect> {
        let Some(thread) = self.threads.get_mut(&id) else {
            return Vec::new();
        };
        let mut wanted = thread.steered.iter_mut().filter(|of| !of.taken_back);
        let Some(of) = wanted.find(|of| of.message.id == number) else {
            return Vec::new();
        };
        of.taken_back = true;
        vec![order(id, Command::TakeBack(SteerId(number)))]
    }
}

/// Whether the message is a command the agent carries out itself, or may be:
/// only a skill is for the model.
pub(super) fn is_command(draft: &Draft) -> bool {
    let message = draft.message();
    let (name, _) = command_in(&message);
    !name.is_empty() && !name.contains('/') && !name.starts_with(SKILLS)
}

/// Whether the turn that runs in the thread can take a message.
fn can_steer(model: &Model, id: ThreadId) -> bool {
    let Some(thread) = model.threads.get(&id) else {
        return false;
    };
    let setup = &thread.desk.setup;
    // What the turn runs with; none of one that went on by itself since the
    // app started, as nothing was chosen for it.
    let same = thread
        .runs_with
        .is_none_or(|given| given == setup.kept_to())
        && thread
            .runs_on
            .as_ref()
            .is_none_or(|(model, effort)| *model == setup.model && *effort == setup.effort);
    matches!(thread.status, Status::Running | Status::AwaitsApproval)
        && thread.parent.is_none()
        && thread.known != Known::Reading
        && !thread.stopping
        && same
        && setup.agent.can(Ability::Steer)
}

// Selects.

/// The ways a message to the thread can go while it works, the one of a mere
/// Enter first; none where it does not work, takes messages in a way of its
/// own or is answered by one, nor for a command of the app's own, which is
/// done at once.
pub(crate) fn ways(model: &Model, id: ThreadId) -> Vec<Sending> {
    let of = model.threads.get(&id);
    let waits = !matches!(
        select::status(model, id),
        Status::Running | Status::AwaitsApproval
    );
    let own = |thread: &&Thread| {
        (thread.parent.is_none() || thread.is_side_questions()) && thread.asks().is_none()
    };
    let Some(thread) = of.filter(own).filter(|_| !waits) else {
        return Vec::new();
    };
    let can = can_steer(model, id);
    match commands::does(model, id) {
        Some(Does::AtOnce) => return Vec::new(),
        // It goes as Settings has it, whichever way is asked for.
        Some(Does::Skill) if can => return vec![model.settings.sending],
        _ => {}
    }
    if !can || is_command(&thread.desk.draft) {
        return vec![Sending::Queue];
    }
    match model.settings.sending {
        Sending::Steer => vec![Sending::Steer, Sending::Queue],
        Sending::Queue => vec![Sending::Queue, Sending::Steer],
    }
}

/// Whether the queued message of this number could go into the turn.
pub(crate) fn queued_can_steer(model: &Model, id: ThreadId, number: u32) -> bool {
    let queue = model.threads.get(&id).map(|thread| &thread.queue[..]);
    let mut queue = queue.unwrap_or_default().iter();
    can_steer(model, id) && queue.any(|of| of.id == number && !is_command(&of.draft))
}

#[cfg(test)]
mod tests;
