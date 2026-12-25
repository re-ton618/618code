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

use serde::{Deserialize, Serialize};

use super::commands::{self, Does};
use super::settings::Sending;
use super::thread::{Draft, Known, Queued, Status, Thread};
use super::threads::order;
use super::{Effect, Millis, Model, ThreadId, select};
use crate::agent::{Ability, Command, Past, SKILLS, SteerId, command_in};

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
    /// When it was sent.
    pub(super) at: Millis,
    /// The user does not want it any more. The agent may have it by now.
    pub(crate) taken_back: bool,
    /// The agent did not take it, and the turn is to stop.
    refused: bool,
}

/// One of the last run of the app that is in the draft of this one, as it was
/// not known whether the agent had it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct TypedAgain {
    /// When it was sent.
    at: Millis,
    text: String,
    files: Vec<String>,
}

impl TypedAgain {
    /// The same by a clock that is `by` ahead.
    pub(super) fn moved(&self, by: Millis) -> Self {
        Self {
            at: self.at + by,
            ..self.clone()
        }
    }

    /// The agent has it: it was said after it was sent.
    fn is_in(&self, past: &[Past]) -> bool {
        let is = |of: &Past| match of {
            Past::Prompt { at, text } => {
                // With files it goes on with their names.
                let rest = text.strip_prefix(self.text.as_str());
                let same = rest.is_some_and(|rest| rest.is_empty() || !self.files.is_empty());
                same && *at >= self.at - CLOCKS
            }
            _ => false,
        };
        !self.text.trim().is_empty() && past.iter().any(is)
    }
}

impl Thread {
    /// What is on its way, as it is kept for the next run.
    pub(super) fn on_its_way(&self) -> Vec<TypedAgain> {
        let steered = self.steered.iter().filter(|of| !of.taken_back);
        let now = steered.map(|of| TypedAgain {
            at: of.at,
            text: of.message.draft.message().to_string(),
            files: of
                .message
                .draft
                .files
                .iter()
                .map(ToString::to_string)
                .collect(),
        });
        self.typed_again.iter().cloned().chain(now).collect()
    }

    /// What was typed again and is in the `past` goes from the draft, where it
    /// still stands there as it was.
    pub(super) fn forget_taken(&mut self, past: &[Past]) {
        for TypedAgain { text, files, .. } in std::mem::take(&mut self.typed_again)
            .iter()
            .filter(|of| of.is_in(past))
        {
            let draft = &mut self.desk.draft;
            let parts: Vec<&str> = draft.text.split(BETWEEN).collect();
            let own: Vec<&str> = text.split(BETWEEN).collect();
            let Some(at) = parts.windows(own.len()).position(|of| *of == own[..]) else {
                continue;
            };
            let left = [&parts[..at], &parts[at + own.len()..]].concat();
            draft.text = left.join(BETWEEN);
            draft
                .files
                .retain(|file| !files.iter().any(|of| of == file.as_str()));
        }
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
            taken_back: false,
            refused: false,
        });
        order(self.id, command)
    }

    /// All that would be gone with the app, as it is typed or was sent.
    pub(super) fn unsent(&self) -> Draft {
        let steered = self.steered.iter().filter(|of| !of.taken_back);
        let waiting = steered.map(|of| &of.message).chain(&self.queue);
        let waiting = waiting.map(|message| &message.draft);
        let unsent = self.not_taken.iter().chain(waiting).cloned();
        Draft::join(unsent, self.desk.draft.clone())
    }

    /// The agent took the message: it is said now. Whether there was one.
    pub(super) fn steered(&mut self, now: Millis, id: SteerId) -> bool {
        let is = |of: &mut Steered| of.message.id == id.0;
        let Some(taken) = self.steered.extract_if(.., is).next() else {
            return false;
        };
        let Draft { files, .. } = &taken.message.draft;
        let (text, files) = (taken.message.draft.message(), files.clone());
        if self.status.in_turn() {
            self.close_text(now);
            self.said_meanwhile(taken.at, text, files);
        } else {
            // The turn ended just before.
            self.prompted(taken.at, text, files);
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
/// Enter first; none where it does not work, or takes messages in a way of
/// its own, nor for a command of the app's own, which is done at once.
pub(crate) fn ways(model: &Model, id: ThreadId) -> Vec<Sending> {
    let of = model.threads.get(&id);
    let waits = !matches!(
        select::status(model, id),
        Status::Running | Status::AwaitsApproval
    );
    let own = |thread: &&Thread| thread.parent.is_none() || thread.is_side_questions();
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
