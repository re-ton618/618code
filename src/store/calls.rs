//! What the app is asked for over its socket ([`crate::instance`]), by a later
//! start of it or the `618code` command, for as long as it is there.
//!
//! Who waits for a thread is answered as that comes to rest. It is looked
//! whether one did as the model changes, not as text streams in, and only
//! while someone waits; and once more where a subagent that ended may still
//! have it go on.

use std::time::Duration;

use nsh_core::prelude::*;

use super::Store;
use crate::agent::{Millis, ThreadId};
use crate::instance::said::{List, One, Refusal, Request, Sent, Why};
use crate::instance::{Asker, Call, Calls};
use crate::model::Message;
use crate::model::background::Message as BackgroundMessage;
use crate::model::outside::{self, Letter, Message as OutsideMessage, Time};
use crate::model::subagents::Busy;

/// Who waits for which thread.
#[derive(Default)]
struct Waiting {
    calls: Vec<(ThreadId, Call)>,
    /// When it is looked again though nothing changes.
    looks_at: Option<Millis>,
}

type Waits = Stored<Waiting>;

impl Store {
    /// Answers all that is asked.
    pub(super) fn run_calls(&self, mut calls: Calls) {
        let store = *self;
        let waits: Waits = stored(Waiting::default());
        effect(move || {
            store.changes.get();
            untracked(|| store.end_waits(waits));
        });
        spawn(async move {
            while let Some(call) = calls.recv().await {
                // One that ends does not answer: who asked takes its place.
                // And one that gave up was told that nothing was done.
                if store.closing.get() || call.has_left() {
                    continue;
                }
                store.take_call(call, waits);
            }
        });
    }

    fn take_call(&self, call: Call, waits: Waits) {
        match call.request.clone() {
            // It takes the keyboard from what the user does.
            Request::Open { .. } if call.from != Asker::User => {
                let refusal = match call.from {
                    Asker::Unknown => outside::unknown(),
                    _ => {
                        let error = "An agent cannot bring the app in front: that is for the user.";
                        Refusal::new(Why::OnlyUser, error)
                    }
                };
                call.answer(Err::<(), _>(refusal));
            }
            Request::Open { thread: None } => {
                self.dispatch(Message::Background(BackgroundMessage::Opening));
                call.answer(Ok(()));
            }
            Request::Open { thread: Some(name) } => {
                let opened = self.found(&name).and_then(|id| {
                    if self.told(id)?.thread.archived {
                        let error = "That thread is archived.";
                        return Err(Refusal::new(Why::Archived, error));
                    }
                    self.dispatch(Message::Outside(OutsideMessage::Opened(id)));
                    self.told(id)
                });
                call.answer(opened);
            }
            Request::List { all } => {
                let threads = self.peek(|model| outside::list(model, self.time(), all));
                call.answer(Ok(List { threads }));
            }
            Request::Status { thread: None } => call.answer(Ok(self.peek(outside::whole))),
            Request::Status { thread: Some(name) } => {
                call.answer(self.found(&name).and_then(|id| self.told(id)));
            }
            Request::Send { thread, text, way } => {
                let from = call.from;
                let sent = self.found(&thread);
                call.answer(sent.and_then(|id| self.send_letter(id, Letter { text, way, from })));
            }
            Request::Pair if call.from != Asker::User => {
                let refusal = match call.from {
                    Asker::Unknown => outside::unknown(),
                    _ => {
                        let error = "An agent cannot pair a phone: that is for the user.";
                        Refusal::new(Why::OnlyUser, error)
                    }
                };
                call.answer(Err::<(), _>(refusal));
            }
            Request::Pair => self.ask_code(call),
            Request::Wait { thread } => {
                let id = ThreadId(thread);
                if call.from == Asker::Agent(id) {
                    let error = "An agent cannot wait for its own thread: that is at work until \
                                 the agent is done waiting.";
                    let refusal = Refusal::new(Why::OwnThread, error);
                    return call.answer(Err::<(), _>(refusal));
                }
                waits.with(|waits| waits.calls.push((id, call)));
                self.end_waits(waits);
            }
        }
    }

    fn time(&self) -> Time {
        Time {
            epoch: untracked(|| self.epoch.get()),
            now: self.now(),
        }
    }

    fn found(&self, name: &str) -> Result<ThreadId, Refusal> {
        self.peek(|model| outside::find(model, name))
    }

    fn told(&self, id: ThreadId) -> Result<One, Refusal> {
        let gone = || Refusal::new(Why::NoThread, format!("Thread {} is gone.", id.0));
        self.peek(|model| outside::one(model, self.time(), id))
            .ok_or_else(gone)
    }

    fn send_letter(&self, id: ThreadId, letter: Letter) -> Result<Sent, Refusal> {
        if let Some(refusal) = self.peek(|model| outside::refusal(model, id, &letter)) {
            return Err(refusal);
        }
        let steered = self.peek(|model| outside::steered(model, id));
        self.dispatch(Message::Outside(OutsideMessage::Sent(id, letter)));
        Ok(Sent {
            went: self.peek(|model| outside::went(model, id, steered)),
            thread: self.told(id)?.thread,
        })
    }

    /// Answers who waited long enough.
    fn end_waits(&self, waits: Waits) {
        let now = self.now();
        let (over, again) = waits.with(|waits| {
            waits.looks_at.take_if(|at| *at <= now);
            let mut again: Option<Millis> = None;
            let over: Vec<_> = self.peek(|model| {
                let is_over = |(id, call): &mut (ThreadId, Call)| {
                    match outside::keeps_waiting(model, now, *id) {
                        Busy::No => return true,
                        Busy::Until(then) => again = Some(again.map_or(then, |at| at.min(then))),
                        Busy::Working => {}
                    }
                    call.has_left()
                };
                waits.calls.extract_if(.., is_over).collect()
            });
            // One look that is to come does for all until then.
            let again = again.filter(|then| waits.looks_at.is_none_or(|at| *then < at));
            waits.looks_at = again.or(waits.looks_at);
            (over, again)
        });
        if let Some(then) = again {
            let store = *self;
            let left = Duration::from_millis((then - now).unsigned_abs());
            self.owner.run(|| {
                set_timeout(left, move || store.end_waits(waits));
            });
        }
        for (id, call) in over {
            call.answer(self.told(id));
        }
    }
}
