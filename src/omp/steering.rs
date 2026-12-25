//! Messages for the turn that runs, and what becomes of each.
//!
//! Each goes as a `prompt` that steers. Where a turn still runs OMP takes it in
//! after the step it is at: the message comes to the conversation then, marked
//! `steering`, and is a part of the turn. Where the turn has just ended it
//! begins the next one, and has no such mark. The past of a conversation goes
//! by the same mark ([`super::history`]).
//!
//! So while one is on its way, the end of a turn is held back
//! ([`Steering::held`]) until it is known which of the two it is. A turn that
//! failed goes on with such a message as well.
//!
//! A turn that is stopped while one is on its way is not silenced: OMP may just
//! have taken it. It is told to give back what it did not take, and ends the
//! turn; what came to the conversation until it answers was taken.

use std::collections::VecDeque;

use serde_json::{Value, json};

use super::process::{Line, with_files};
use super::{Link, Numbers, STOP, Turn};
use crate::agent::{Event, Millis, SteerId, TurnOutcome};

/// What the id of the command begins with that takes one back, before the id of
/// its prompt.
const TAKE_BACK: &str = "take-back ";
/// Asks which are still to be taken.
const WAITING: &str = "steers";

#[derive(Default)]
pub(super) struct Steering {
    /// Those on their way, in their order.
    steers: VecDeque<Steer>,
    /// How the turn ended, unless one of them goes on with it.
    held: Option<TurnOutcome>,
    /// The turn is to stop, and OMP was told so.
    pub(super) stopping: bool,
    /// The message that began the turn came to the conversation.
    pub(super) begun: bool,
}

struct Steer {
    message: SteerId,
    /// The id of its prompt.
    prompt: String,
    text: String,
    files: Vec<String>,
    sent: Sent,
    /// It is to be taken back as soon as that can be.
    unwanted: bool,
    /// Its prompt is over: only what is said tells whether it was taken.
    over: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Sent {
    No,
    /// OMP has not said yet that it has it.
    Yes,
    Taken,
}

impl Steering {
    /// For a turn that begins with a message, or `by_itself`.
    pub(super) fn new(by_itself: bool) -> Self {
        Self {
            begun: by_itself,
            ..Self::default()
        }
    }

    fn at(&self, prompt: &str) -> Option<usize> {
        self.steers.iter().position(|steer| steer.prompt == prompt)
    }
}

impl Link {
    pub(super) fn steer(
        &mut self,
        message: SteerId,
        text: String,
        files: Vec<String>,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        // A command that OMP carries out itself has no agent that could take it.
        let own = self.local.as_ref().is_some_and(|local| local.is_own());
        if self.turn.is_none() || own || self.steering.stopping {
            tell(Event::NotSteered(message));
            return;
        }
        self.steering.steers.push_back(Steer {
            message,
            prompt: format!("steer-{}", numbers.next()),
            text,
            files,
            sent: Sent::No,
            unwanted: false,
            over: false,
        });
        self.go_on();
    }

    /// Sends those that wait, once the message is sent that began the turn.
    pub(super) fn send_steers(&mut self) {
        let Some(pipe) = &self.pipe else { return };
        let steers = self.steering.steers.iter_mut();
        for steer in steers.filter(|steer| steer.sent == Sent::No) {
            steer.sent = Sent::Yes;
            pipe.send(Line::Prompt {
                id: steer.prompt.clone(),
                text: steer.text.clone(),
                files: steer.files.clone(),
                steers: true,
            });
        }
    }

    pub(super) fn take_back(
        &mut self,
        now: Millis,
        message: SteerId,
        tell: &mut impl FnMut(Event),
    ) {
        let mut steers = self.steering.steers.iter_mut();
        let Some(at) = steers.position(|steer| steer.message == message) else {
            return;
        };
        let steer = &mut self.steering.steers[at];
        if steer.sent == Sent::No {
            return self.not_steered(now, at, tell);
        }
        steer.unwanted = true;
        if steer.sent == Sent::Taken {
            self.ask_back(at);
        }
    }

    fn ask_back(&self, at: usize) {
        let steer = &self.steering.steers[at];
        self.send(json!({
            "id": format!("{TAKE_BACK}{}", steer.prompt), "type": "remove_queued_message",
            "message": with_files(&steer.text, &steer.files), "queue": "steering",
        }));
    }

    /// The one at this place is not taken, and will not be.
    fn not_steered(&mut self, now: Millis, at: usize, tell: &mut impl FnMut(Event)) {
        if let Some(steer) = self.steering.steers.remove(at) {
            tell(Event::NotSteered(steer.message));
        }
        self.settle(now, tell);
    }

    /// The turn ends where nothing is left that could go on with it.
    fn settle(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        if self.steering.steers.is_empty()
            && !self.steering.stopping
            && let Some(outcome) = self.steering.held.take()
        {
            self.end(now, outcome, tell);
        }
    }

    /// Takes in the answer to a command; whether it was about one of them.
    pub(super) fn steer_answered(
        &mut self,
        now: Millis,
        said: &Value,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let id = said["id"].as_str().unwrap_or_default();
        let (succeeded, data) = (said["success"] == true, &said["data"]);
        if id == WAITING {
            let waits = &data["queuedMessages"]["steering"];
            let waits: Vec<&str> = waits
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let gone = |steer: &Steer| {
                steer.over && !waits.contains(&&*with_files(&steer.text, &steer.files))
            };
            while let Some(at) = self.steering.steers.iter().position(gone) {
                self.not_steered(now, at, tell);
            }
            return true;
        }
        if let Some(prompt) = id.strip_prefix(TAKE_BACK) {
            let Some(at) = self.steering.at(prompt) else {
                return true;
            };
            let removed = data["removed"] == true;
            self.steering.steers[at].unwanted = false;
            if removed {
                // Of those that say the same OMP gives the first back.
                let steers = &mut self.steering.steers;
                let says = |steer: &Steer| with_files(&steer.text, &steer.files);
                let of =
                    |steer: &Steer| steer.sent == Sent::Taken && says(steer) == says(&steers[at]);
                let first = steers.iter().position(of).unwrap_or(at);
                let (given, wanted) = (steers[first].message, steers[at].message);
                (steers[first].message, steers[at].message) = (wanted, given);
                self.not_steered(now, first, tell);
            }
            return true;
        }
        let Some(at) = self.steering.at(id) else {
            return false;
        };
        if !succeeded {
            self.not_steered(now, at, tell);
        } else if data["agentInvoked"] == false {
            // OMP knew it for a command after all, and carried it out.
            if let Some(steer) = self.steering.steers.remove(at) {
                tell(Event::Steered(steer.message));
            }
            self.settle(now, tell);
        } else {
            let steer = &mut self.steering.steers[at];
            steer.sent = Sent::Taken;
            if steer.unwanted {
                self.ask_back(at);
            }
        }
        true
    }

    /// The prompt of this id is over; whether it was one of them.
    pub(super) fn steer_over(
        &mut self,
        now: Millis,
        id: &Value,
        aborted: bool,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let Some(at) = id.as_str().and_then(|id| self.steering.at(id)) else {
            return false;
        };
        if self.steering.stopping {
            // The answer to that says what became of it.
        } else if aborted {
            self.not_steered(now, at, tell);
        } else {
            // It may be told of before the message is.
            self.steering.steers[at].over = true;
            self.send(json!({ "id": WAITING, "type": "get_state" }));
        }
        true
    }

    /// Whether the end of the turn is to wait for what becomes of them. Those
    /// that were not sent go with it.
    pub(super) fn ends_after_steers(
        &mut self,
        outcome: &TurnOutcome,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let mut steers = self.steering.steers.iter();
        let waits = self.steering.stopping || steers.any(|steer| steer.sent != Sent::No);
        if waits {
            self.steering.held = Some(outcome.clone());
        } else {
            self.gives_up(tell);
        }
        waits
    }

    /// Takes in a message that is whole, if it is the user's and one of them;
    /// whether it is.
    pub(super) fn steered(&mut self, message: &Value, tell: &mut impl FnMut(Event)) -> bool {
        let skill = message["role"] == "custom" && message["customType"] == "skill-prompt";
        if message["attribution"] == "agent" || !(message["role"] == "user" || skill) {
            return false;
        }
        let marked = message["steering"] == true;
        let steering = &mut self.steering;
        if !marked && steering.held.is_none() && !steering.begun {
            steering.begun = true;
            return false;
        }
        let Some(steer) = steering.steers.pop_front() else {
            return false;
        };
        if let Some(outcome) = steering.held.take() {
            // The prompt that began the turn is over.
            self.turn = Some(if steer.over {
                Turn::Own
            } else {
                Turn::Prompted(steer.prompt)
            });
            if !marked {
                self.begins_anew(outcome, tell);
            }
        }
        tell(Event::Steered(steer.message));
        true
    }

    /// The turn ended and another begins, in the same breath.
    fn begins_anew(&mut self, ended: TurnOutcome, tell: &mut impl FnMut(Event)) {
        self.calls.clear();
        self.asked.clear();
        (self.local, self.complaint, self.capped) = (None, None, None);
        tell(Event::TurnEnded(ended));
    }

    /// The agent says or does something. Where the turn ended, and it is not
    /// one of them that it goes on with, something woke it.
    pub(super) fn wakes(&mut self, tell: &mut impl FnMut(Event)) {
        if self.steering.stopping {
            return;
        }
        if let Some(outcome) = self.steering.held.take() {
            self.begins_anew(outcome, tell);
            self.turn = Some(Turn::Own);
            tell(Event::Woke);
        }
    }

    /// The turn is to stop. Whether it ends only as OMP answered, because one
    /// is on its way that it may have taken.
    pub(super) fn stops_later(&mut self) -> bool {
        let steering = &mut self.steering;
        steering.stopping = steering.steers.iter().any(|steer| steer.sent != Sent::No);
        if steering.stopping {
            self.asked.clear();
            self.send(json!({ "id": STOP, "type": "abort_and_restore_queue" }));
        }
        self.steering.stopping
    }

    /// OMP stopped, and has nothing more to say of the turn: if that is still
    /// to end, it does.
    pub(super) fn stopped(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        self.muted = false;
        if !self.steering.stopping {
            return;
        }
        let outcome = self.steering.held.take().unwrap_or(TurnOutcome::Stopped);
        self.gives_up(tell);
        (self.turn, self.local, self.room) = (None, None, None);
        self.asked.clear();
        self.rests_since = now;
        tell(Event::TurnEnded(outcome));
    }

    /// None of them is taken any more. Whether there were any.
    pub(super) fn gives_up(&mut self, tell: &mut impl FnMut(Event)) -> bool {
        let steers = std::mem::take(&mut self.steering).steers;
        let any = !steers.is_empty();
        for steer in steers {
            tell(Event::NotSteered(steer.message));
        }
        any
    }
}
