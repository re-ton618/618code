//! What the app is asked for over its socket ([`crate::instance`]), by a later
//! start of it or the `618code` command, for as long as it is there.
//!
//! Who waits for a thread is answered as that comes to rest. It is looked
//! whether one did as the model changes, not as text streams in, and only
//! while someone waits.

use nsh_core::prelude::*;

use super::Store;
use crate::agent::ThreadId;
use crate::instance::said::{List, One, Refusal, Request, Sent, Why};
use crate::instance::{Call, Calls};
use crate::model::Message;
use crate::model::background::Message as BackgroundMessage;
use crate::model::outside::{self, Letter, Message as OutsideMessage};

/// Who waits for which thread.
type Waits = Stored<Vec<(ThreadId, Call)>>;

impl Store {
    /// Answers all that is asked.
    pub(super) fn run_calls(&self, mut calls: Calls) {
        let store = *self;
        let waits: Waits = stored(Vec::new());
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
        let epoch = untracked(|| self.epoch.get());
        match call.request.clone() {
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
                let threads = self.peek(|model| outside::list(model, epoch, all));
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
            Request::Wait { thread } => {
                let id = ThreadId(thread);
                if call.from == Some(id) {
                    let error = "An agent cannot wait for its own thread: that is at work until \
                                 the agent is done waiting.";
                    let refusal = Refusal::new(Why::OwnThread, error);
                    return call.answer(Err::<(), _>(refusal));
                }
                waits.with(|waits| waits.push((id, call)));
                self.end_waits(waits);
            }
        }
    }

    fn found(&self, name: &str) -> Result<ThreadId, Refusal> {
        self.peek(|model| outside::find(model, name))
    }

    fn told(&self, id: ThreadId) -> Result<One, Refusal> {
        let epoch = untracked(|| self.epoch.get());
        let gone = || Refusal::new(Why::NoThread, format!("Thread {} is gone.", id.0));
        self.peek(|model| outside::one(model, epoch, id))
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
        let over = waits.with(|waits| {
            if waits.is_empty() {
                return Vec::new();
            }
            self.peek(|model| {
                let is_over = |(id, call): &mut (ThreadId, Call)| {
                    outside::is_waited_for(model, *id) || call.has_left()
                };
                waits.extract_if(.., is_over).collect()
            })
        });
        for (id, call) in over {
            call.answer(self.told(id));
        }
    }
}
