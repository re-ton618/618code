//! The commands a thread's process carries out itself, without its agent, and
//! the room it makes in the model's context, asked to or by itself.
//!
//! OMP answers the prompt of such a command at once, with that no agent was
//! needed: that ends the turn. What it had to say came before. Only one that
//! makes room goes on after that answer, and what it says is the last of it.
//!
//! How much room was made is not told: it is asked for, and the turn does
//! not end before the answer.

use serde_json::{Value, json};

use super::{Link, ROOM};
use crate::agent::{Event, MadeRoom, Millis, SKILLS, TurnOutcome, command_in};

/// The commands that go on after they are answered.
const LONG: [&str; 2] = ["compact", "handoff"];

/// A command that was sent as the turn's message.
pub(super) struct Local {
    /// As it was typed.
    text: String,
    /// It goes on after OMP answered.
    long: bool,
    answered: bool,
    /// It said what it had to say.
    told: bool,
    /// The conversation was summed up, or could not be.
    made: Option<Made>,
    /// The message the model got instead of it was told of.
    reworded: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Made {
    Room,
    /// What it says next is why not.
    Nothing,
}

impl Local {
    pub(super) fn of(text: &str) -> Option<Self> {
        let (name, _) = command_in(text);
        (!name.is_empty()).then(|| Self {
            text: text.to_owned(),
            long: LONG.contains(&name),
            answered: false,
            told: false,
            made: None,
            reworded: false,
        })
    }

    /// Whether it is the command `name`.
    pub(super) fn is(&self, name: &str) -> bool {
        command_in(&self.text).0 == name
    }

    /// Whether OMP carries it out itself, as far as is known: a skill, and
    /// what became a message, is for the agent.
    pub(super) fn is_own(&self) -> bool {
        let (name, _) = command_in(&self.text);
        !self.reworded && !name.starts_with(SKILLS)
    }
}

/// Room that was made, while it is asked how much.
pub(super) struct Room {
    before: u32,
    summary: String,
    /// How the turn ended meanwhile.
    ending: Option<TurnOutcome>,
}

impl Link {
    /// Takes what a command says.
    pub(super) fn printed(&mut self, now: Millis, text: &str, tell: &mut impl FnMut(Event)) {
        let made = self.local.as_mut().and_then(|local| {
            local.told = true;
            local.made
        });
        match made {
            // It is told as that.
            Some(Made::Room) => {}
            Some(Made::Nothing) => {
                self.end(now, TurnOutcome::Failed(text.to_owned().into()), tell);
                return;
            }
            None => tell(Event::Printed(without_fences(text))),
        }
        self.end_local(now, tell);
    }

    /// OMP answered the turn's prompt: no agent is needed for it.
    pub(super) fn answered_itself(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        match &mut self.local {
            Some(local) => {
                local.answered = true;
                self.end_local(now, tell);
            }
            None => self.end(now, TurnOutcome::Finished, tell),
        }
    }

    fn end_local(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        let done = |local: &Local| local.answered && (local.told || !local.long);
        if self.local.as_ref().is_some_and(done) {
            self.end(now, TurnOutcome::Finished, tell);
        }
    }

    /// The conversation was summed up, or was not after all.
    pub(super) fn summed_up(&mut self, said: &Value, tell: &mut impl FnMut(Event)) {
        let result = &said["result"];
        let made = if let Some(summary) = result["summary"].as_str() {
            self.room = Some(Room {
                before: result["tokensBefore"].as_u64().unwrap_or_default() as u32,
                summary: summary.to_owned(),
                ending: None,
            });
            self.send(json!({ "id": ROOM, "type": "get_state" }));
            Some(Made::Room)
        } else if said["errorMessage"].is_string() && said["skipped"] != true {
            Some(Made::Nothing)
        } else {
            None
        };
        if said["type"] == "manual_compaction_end"
            && let Some(local) = &mut self.local
        {
            local.made = made;
        } else {
            tell(Event::Doing("Working".into()));
        }
    }

    /// Takes in the answer to how much room there is now.
    pub(super) fn room_told(&mut self, now: Millis, state: &Value, tell: &mut impl FnMut(Event)) {
        // The turn it was of was stopped.
        let Some(room) = self.room.take() else { return };
        let after = state["contextUsage"]["tokens"].as_u64();
        let after = after.map(|tokens| tokens as u32);
        tell(Event::MadeRoom(MadeRoom {
            before: room.before,
            after,
            summary: room.summary.into(),
        }));
        if let Some(used) = after {
            tell(Event::ContextChanged { used });
        }
        if let Some(outcome) = room.ending {
            self.end(now, outcome, tell);
        }
    }

    /// The agent begins something. Where all that is left of the turn is that
    /// answer, or OMP's to a command that is done, this is not of it: it ends
    /// without.
    pub(super) fn begins(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        let done = |local: &Local| local.long && (local.told || local.made == Some(Made::Room));
        let done = self.local.as_ref().is_some_and(done);
        match &mut self.room {
            Some(room) if done || room.ending.is_some() => {
                room.ending.get_or_insert(TurnOutcome::Finished);
                self.room_told(now, &Value::Null, tell);
            }
            None if done => self.end(now, TurnOutcome::Finished, tell),
            _ => {}
        }
    }

    /// Whether the end of the turn waits for that answer.
    pub(super) fn ends_later(&mut self, outcome: &TurnOutcome) -> bool {
        let Some(room) = &mut self.room else {
            return false;
        };
        room.ending = Some(outcome.clone());
        true
    }

    /// Takes in a message that is whole: the one the turn's command became
    /// for the model is what a past has in its place.
    pub(super) fn reworded(
        &mut self,
        message: &Value,
        epoch: Millis,
        tell: &mut impl FnMut(Event),
    ) {
        let Some(local) = self.local.as_mut().filter(|local| !local.reworded) else {
            return;
        };
        if message["role"] != "user" || message["attribution"] == "agent" {
            return;
        }
        local.reworded = true;
        if let Some(at) = super::history::time(message)
            && super::history::said(&message["content"]) != local.text
        {
            tell(Event::Reworded { at: at - epoch });
        }
    }
}

/// Some of it is Markdown, for the fences alone: it is shown as it is.
fn without_fences(text: &str) -> String {
    let lines = text.lines().filter(|line| !line.starts_with("```"));
    lines
        .collect::<Vec<_>>()
        .join("\n")
        .trim_matches('\n')
        .to_owned()
}
