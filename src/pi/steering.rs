//! Messages for the turn that runs, and what becomes of each.
//!
//! Each goes as a `prompt` that steers. Pi answers whether it is `queued`, and
//! is taken in after the step the agent is at, as a message that is told like
//! any other; or `started`, as the turn was over just then: it begins the next
//! one. So while one is on its way, the end of a turn is held back
//! ([`Steering::held`]).
//!
//! Pi gives back all that is queued or nothing (`clear_queue`): to take one
//! back, the others are sent once more. One that Pi has not answered yet is not
//! queued yet either, and is taken back once it is.
//!
//! A turn that is stopped while one is on its way is not silenced: Pi may just
//! have taken it. The queue is cleared, or Pi would go on with it, and the turn
//! ends once every one was answered for.

use serde_json::{Value, json};

use super::messages::asked;
use super::{Link, Turn, commands};
use crate::agent::{Event, Millis, SteerId, TurnOutcome, command_in};
use crate::agents::Numbers;
use crate::omp::process::{Line, with_files};

/// The command whose answer has what was queued.
pub(super) const CLEAR: &str = "clear";

#[derive(Default)]
pub(super) struct Steering {
    /// Those on their way, in their order.
    steers: Vec<Steer>,
    /// How the turn ended, unless one of them goes on with it.
    held: Option<TurnOutcome>,
    /// The turn is to stop, and Pi was told so.
    pub(super) stopping: bool,
    /// How often the queue was cleared without an answer yet.
    clears: u32,
    /// How many were sent: each has a prompt of its own.
    sent: u32,
    /// The prompts nobody waits for any more, as the turn was stopped twice,
    /// and that Pi has not answered.
    left: Vec<String>,
}

struct Steer {
    message: SteerId,
    /// The id of its prompt.
    prompt: String,
    text: String,
    files: Vec<String>,
    is: Is,
    /// It is to be taken back as soon as that can be.
    unwanted: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    /// Not sent.
    Here,
    /// Not answered.
    Sent,
    Queued,
}

impl Steering {
    fn any(&self, is: Is) -> bool {
        self.steers.iter().any(|steer| steer.is == is)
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
        // A command that is carried out without the agent has none that could
        // take it.
        let own = |turn: &Turn| {
            self.of_extensions.contains(command_in(&turn.typed).0)
                || commands::compact("", &turn.typed).is_some()
        };
        if self.steering.stopping || self.turn.as_ref().is_none_or(own) {
            tell(Event::NotSteered(message));
            return;
        }
        self.steering.steers.push(Steer {
            message,
            prompt: format!("steer-{}", numbers.next()),
            text,
            files,
            is: Is::Here,
            unwanted: false,
        });
        self.go_on();
    }

    /// Sends those that wait, once the message is sent that began the turn.
    pub(super) fn send_steers(&mut self) {
        let steers = self.steering.steers.iter_mut();
        for steer in steers.filter(|steer| steer.is == Is::Here) {
            steer.is = Is::Sent;
            self.pipe.send(Line::Prompt {
                id: steer.prompt.clone(),
                text: steer.text.clone(),
                files: steer.files.clone(),
                steers: true,
            });
        }
    }

    /// The app ends: Pi would take in what is queued as it ends too, and the
    /// app keeps that as not sent.
    pub(super) fn quits(&self) {
        let mut steers = self.steering.steers.iter();
        if steers.any(|steer| steer.is != Is::Here) {
            self.send(json!({ "id": CLEAR, "type": "clear_queue" }));
        }
    }

    /// The turn that is to stop ends, or another begins, without waiting for
    /// what becomes of them.
    pub(super) fn leaves_steers(&mut self) {
        let Steering { steers, left, .. } = std::mem::take(&mut self.steering);
        let sent = steers.into_iter().filter(|steer| steer.is == Is::Sent);
        self.steering.left = left.into_iter().chain(sent.map(|of| of.prompt)).collect();
    }

    pub(super) fn take_back(
        &mut self,
        now: Millis,
        message: SteerId,
        tell: &mut impl FnMut(Event),
    ) {
        let mut steers = self.steering.steers.iter_mut();
        let Some(steer) = steers.find(|steer| steer.message == message) else {
            return;
        };
        steer.unwanted = true;
        match steer.is {
            Is::Here => {
                self.give_back(|steer| steer.message == message, tell);
                self.settle(now, tell);
            }
            Is::Sent => {}
            Is::Queued => self.clear(),
        }
    }

    fn clear(&mut self) {
        self.steering.clears += 1;
        self.send(json!({ "id": CLEAR, "type": "clear_queue" }));
    }

    /// Tells of those `which` that they were not taken.
    fn give_back(&mut self, which: impl Fn(&Steer) -> bool, tell: &mut impl FnMut(Event)) {
        let steers = &mut self.steering.steers;
        for steer in steers.extract_if(.., |steer| which(steer)) {
            tell(Event::NotSteered(steer.message));
        }
    }

    /// Takes in what was queued until now and is not any more.
    pub(super) fn cleared(&mut self, now: Millis, data: &Value, tell: &mut impl FnMut(Event)) {
        self.steering.clears = self.steering.clears.saturating_sub(1);
        let count = data["steering"].as_array().map_or(0, Vec::len);
        let queued = |steer: &&mut Steer| steer.is == Is::Queued;
        let steers = self.steering.steers.iter_mut();
        // The first ones may have left it, and are about to be told of.
        for steer in steers.rev().filter(queued).take(count) {
            steer.is = Is::Here;
        }
        if self.steering.stopping || self.steering.held.is_some() {
            self.give_back(|steer| steer.is != Is::Sent, tell);
        } else {
            self.give_back(|steer| steer.is == Is::Here && steer.unwanted, tell);
            // What had left it was wanted back too late.
            let queued = self.steering.steers.iter_mut();
            for steer in queued.filter(|steer| steer.is == Is::Queued) {
                steer.unwanted = false;
            }
            let sent = &mut self.steering.sent;
            for steer in &mut self.steering.steers {
                if steer.is == Is::Here {
                    *sent += 1;
                    steer.prompt = format!("{}-{sent}", steer.prompt);
                }
            }
        }
        self.settle(now, tell);
    }

    /// Takes in the answer to a prompt; whether it was one of them.
    pub(super) fn steer_answered(
        &mut self,
        now: Millis,
        said: &Value,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let id = said["id"].as_str().unwrap_or_default();
        if self.steering.left.iter().any(|left| left == id) {
            self.steering.left.retain(|left| left != id);
            match said["data"]["disposition"].as_str() {
                Some("queued") => self.clear(),
                Some("started") => self.abort(),
                _ => {}
            }
            return true;
        }
        let mut steers = self.steering.steers.iter();
        let Some(at) = steers.position(|steer| steer.prompt == id) else {
            return false;
        };
        if said["success"] != true {
            self.give_back(|steer| steer.prompt == id, tell);
        } else if said["data"]["disposition"] == "queued" {
            let steer = &mut self.steering.steers[at];
            steer.is = Is::Queued;
            // At rest nothing would take it.
            if steer.unwanted || self.steering.stopping || self.steering.held.is_some() {
                self.clear();
            }
        } else {
            let steer = self.steering.steers.remove(at);
            if said["data"]["disposition"] == "started" {
                self.calls.clear();
                self.cancel_all();
                if let Some(ended) = self.steering.held.take() {
                    tell(Event::TurnEnded(ended));
                }
                self.turn = Some(Turn {
                    prompt: Some(steer.prompt),
                    typed: steer.text,
                    given: false,
                    outcome: TurnOutcome::Finished,
                });
                if self.steering.stopping {
                    self.abort();
                }
            }
            tell(Event::Steered(steer.message));
        }
        self.settle(now, tell);
        true
    }

    /// Takes in a message of the user's that is whole, where it is not what
    /// began the turn.
    pub(super) fn steered(&mut self, message: &Value, epoch: Millis, tell: &mut impl FnMut(Event)) {
        let says = asked(&message["content"]);
        let steers = &mut self.steering.steers;
        // A skill is told of in full, and an image may be missing.
        let is = |steer: &Steer| with_files(&steer.text, &steer.files) == says;
        let at = steers.iter().position(is).unwrap_or(0);
        // One of an extension's.
        if steers.is_empty() {
            return;
        }
        let steer = steers.remove(at);
        tell(Event::Steered(steer.message));
        if !is(&steer)
            && steer.text.starts_with('/')
            && let Some(at) = message["timestamp"].as_i64()
        {
            tell(Event::Reworded { at: at - epoch });
        }
    }

    /// Whether the end of the turn is to wait for what becomes of them. Those
    /// that were not sent go with it.
    pub(super) fn ends_after_steers(
        &mut self,
        outcome: &TurnOutcome,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        self.give_back(|steer| steer.is == Is::Here, tell);
        if !self.steering.stopping && self.steering.steers.is_empty() {
            return false;
        }
        self.steering.held = Some(outcome.clone());
        // At rest nothing takes them.
        if self.steering.any(Is::Queued) && self.steering.clears == 0 {
            self.clear();
        }
        true
    }

    /// The turn ends where nothing is left that could go on with it, or that
    /// Pi has not answered.
    pub(super) fn settle(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        let steering = &mut self.steering;
        if steering.stopping {
            let answers = self.stops > 0 || steering.clears > 0 || self.sent.is_some();
            if answers || steering.any(Is::Sent) {
                return;
            }
            let outcome = steering.held.take().unwrap_or(TurnOutcome::Stopped);
            self.gives_up(tell);
            self.end(now, outcome, tell);
        } else if steering.steers.is_empty()
            && let Some(outcome) = steering.held.take()
        {
            self.end(now, outcome, tell);
        }
    }

    /// The turn is to stop. Whether it ends only as Pi answered, because one
    /// is on its way that it may have taken.
    pub(super) fn stops_later(&mut self) -> bool {
        let mut steers = self.steering.steers.iter();
        if !steers.any(|steer| steer.is != Is::Here) {
            return false;
        }
        self.steering.stopping = true;
        self.cancel_all();
        self.clear();
        self.abort();
        true
    }

    /// None of them is taken any more. Whether there were any.
    pub(super) fn gives_up(&mut self, tell: &mut impl FnMut(Event)) -> bool {
        let left = std::mem::take(&mut self.steering.left);
        let steers = std::mem::take(&mut self.steering).steers;
        self.steering.left = left;
        let any = !steers.is_empty();
        for steer in steers {
            tell(Event::NotSteered(steer.message));
        }
        any
    }
}
