//! What is on its way in a thread, done on the copy once more: the computer told
//! something else of the thread, and did not hear of that yet.

use super::OnItsWay;
use crate::agent::RequestId;
use crate::model::aim::Aim;
use crate::model::aside::{self, Message as AsideMessage};
use crate::model::computer::takes;
use crate::model::steering::Way;
use crate::model::thread::Setup;
use crate::model::threads::{self, Message as ThreadMessage};
use crate::model::{Millis, Model, ThreadId};
use crate::remote::wire::Act;

impl Model {
    /// Does once more on the copy what is on its way in the thread.
    pub(in crate::model::computer) fn do_again(&mut self, now: Millis, id: ThreadId) {
        let Some(of) = &mut self.computer else {
            return;
        };
        let acts = of.does.acts.iter().enumerate();
        let acts: Vec<_> = acts
            .filter(|(_, act)| act.thread() == id)
            .map(|(at, act)| (at, act.clone()))
            .collect();
        if acts.is_empty() {
            return;
        }
        of.does.again = true;
        // How far one read, and what is typed since, is not of that.
        let kept = self.threads.get(&id);
        let kept = kept.map(|of| (of.view.scroll, of.desk.draft.clone()));
        for (at, act) in acts {
            let length = self.threads.get(&id).map(|of| of.conversation.len());
            self.do_act(now, id, &act);
            if act.is_message() {
                let shows = self.shows_since(id, length.unwrap_or_default());
                let acts = self.computer.as_mut().map(|of| &mut of.does.acts);
                if let Some(act) = acts.and_then(|acts| acts.get_mut(at)) {
                    (act.entry, act.queued) = shows;
                }
            }
        }
        if let (Some(thread), Some(kept)) = (self.threads.get_mut(&id), kept) {
            (thread.view.scroll, thread.desk.draft) = kept;
        }
        if let Some(of) = &mut self.computer {
            of.does.again = false;
        }
    }

    /// What it is for the store to do was done as the user did it.
    fn do_act(&mut self, now: Millis, id: ThreadId, act: &OnItsWay) {
        let message = match &act.act {
            Act::Start { .. } => {
                self.send(now, id, act.draft(), Way::Set, Aim::Message);
                return;
            }
            Act::Send { other_way, .. } => {
                let way = if *other_way { Way::Other } else { Way::Set };
                self.send(now, id, act.draft(), way, Aim::Message);
                return;
            }
            Act::SetUp { setup, .. } => {
                let setup: Setup = takes::setup(setup.clone());
                if let Some(thread) = self.threads.get_mut(&id) {
                    thread.limits_are(setup.limits);
                    thread.desk.setup = setup;
                }
                return;
            }
            Act::Settle { .. } | Act::Snooze { .. } | Act::BringBack { .. } => {
                let seen = aside::seen(self, id);
                let ahead = self.computer.as_ref().and_then(|of| of.ahead);
                let message = match act.act {
                    Act::Snooze { until, .. } => {
                        AsideMessage::Snoozed(id, until - ahead.unwrap_or_default(), seen)
                    }
                    Act::BringBack { .. } => AsideMessage::BroughtBack(id),
                    _ => AsideMessage::Settled(id, seen),
                };
                aside::update(self, now, message);
                return;
            }
            // They are typed; and what is no thread's changes none.
            Act::TypedAgain { .. } | Act::AddFolder { .. } | Act::Unknown => return,
            Act::Stop { .. } => ThreadMessage::Stopped(id),
            Act::Decide {
                request, decision, ..
            } => ThreadMessage::Decided {
                thread: id,
                request: RequestId(*request),
                decision: (*decision).into(),
            },
            Act::Reply { request, text, .. } => ThreadMessage::Replied {
                thread: id,
                request: RequestId(*request),
                text: text.clone().into(),
            },
            Act::Unqueue { message, .. } => ThreadMessage::Unqueued(id, *message),
            Act::SteerQueued { message, .. } => ThreadMessage::QueuedSteered(id, *message),
            Act::TakeBack { message, .. } => ThreadMessage::TakenBack(id, *message),
            Act::PutLimitAway { .. } => ThreadMessage::LimitPutAway(id),
            Act::Archive { .. } => ThreadMessage::Archived(id),
            Act::Mute { muted, .. } => ThreadMessage::Muted(id, *muted),
            Act::ReadAgain { .. } => ThreadMessage::ReadAgain(id),
        };
        threads::update(self, now, message);
    }
}
