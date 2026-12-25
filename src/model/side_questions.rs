//! Questions about a thread that are not to be a part of it: they are answered
//! beside it, while it works or rests, and it is told nothing of them.
//!
//! They have a tab, with one question after the other. As that of a subagent
//! it is of a [`Thread`] with a [`Parent`], so it is drawn, scrolled and
//! streamed into as any other, and is in none of the user's lists, counts and
//! figures. There is one for a thread, whose agent keeps what was asked and
//! answered: it is read again as the tab first shows. One question is answered
//! at a time, and what is asked meanwhile waits for that. It is answered with
//! what the thread runs with, and is no reason to change that.

use nsh_core::prelude::SharedString;

use super::subagents::Parent;
use super::tabs::{Kind, Message as TabMessage};
use super::thread::{Desk, Draft, Known, Thread};
use super::{Effect, Millis, Model, Reach, ThreadId};
use crate::agent::{Ability, Command, Event, SideOrder, TurnOutcome};

/// What it is called where nothing says what it is about.
const TITLE: &str = "Aside";

impl Thread {
    /// The questions about the thread `about`.
    pub(super) fn side_questions(id: ThreadId, about: &Self) -> Self {
        let desk = Desk {
            draft: Draft::default(),
            setup: about.desk.setup.clone(),
            project: about.desk.project,
        };
        let mut thread = Self::new(id, desk, about.changed_at);
        thread.title = TITLE.into();
        thread.known = Known::Unread;
        thread.parent = Some(Parent::side_questions(about.id));
        thread
    }

    pub(crate) fn is_side_questions(&self) -> bool {
        self.parent
            .as_ref()
            .is_some_and(|parent| parent.side_questions)
    }
}

impl Model {
    /// Shows the questions about the thread in a tab beside its own, and asks
    /// one, if there is any.
    pub(super) fn ask_on_side(&mut self, now: Millis, about: ThreadId, asks: Draft) -> Vec<Effect> {
        if !can_ask(self, about) {
            return Vec::new();
        }
        let id = of(self, about).unwrap_or_else(|| {
            let id = ThreadId(self.next_thread);
            self.next_thread += 1;
            let side = Thread::side_questions(id, &self.threads[&about]);
            self.threads.insert(id, side);
            id
        });
        let kind = Kind::Thread(id);
        let beside = Kind::Thread(about);
        let mut effects = match (self.windows.window_of(kind), self.windows.window_of(beside)) {
            (None, Some(window)) => self.arrange(window, TabMessage::OpenBeside { kind, beside }),
            (home, _) => self.show(home.unwrap_or_default(), kind),
        };
        effects.push(Effect::FocusComposer(id));
        if self.threads[&id].known == Known::Unread {
            effects.extend(self.read(id));
        }
        if !asks.is_empty() {
            effects.extend(self.enqueue(now, id, asks));
        }
        effects.push(Effect::SaveWork);
        effects
    }

    /// Takes in what the agent of `about` told of a question on the side.
    pub(super) fn side_told(
        &mut self,
        at: Millis,
        about: ThreadId,
        event: Event,
    ) -> (Reach, Option<Effect>) {
        let id = of(self, about);
        let Some((id, thread)) = id.and_then(|id| Some((id, self.threads.get_mut(&id)?))) else {
            return (Reach::Nothing, None);
        };
        let reach = match event {
            Event::Remembered(past) if thread.known == Known::Reading => {
                thread.remember(past);
                Reach::Model
            }
            // It was stopped.
            _ if !thread.status.in_turn() => return (Reach::Nothing, None),
            event => {
                let gives_up = matches!(
                    &event,
                    Event::TurnEnded(TurnOutcome::Failed(_) | TurnOutcome::Stopped)
                );
                let reach = thread.apply(at, event);
                if gives_up {
                    thread.unqueue_all();
                }
                reach
            }
        };
        (reach, self.go_on(at, id))
    }

    /// Asks the question of the turn that begins in `id`.
    pub(super) fn ask(&self, id: ThreadId, draft: &Draft) -> Option<Command> {
        let about = self.threads.get(&id)?.works_for()?;
        Some(Command::Side(SideOrder::Ask {
            question: draft.message(),
            files: draft.files.clone(),
            setup: self.runs_as(about)?,
        }))
    }
}

// Selects.

/// Where the questions about a thread are, once there is something to show.
pub(crate) fn of(model: &Model, about: ThreadId) -> Option<ThreadId> {
    let mut threads = model.threads.values();
    let side = threads.find(|of| of.is_side_questions() && of.works_for() == Some(about));
    side.map(|of| of.id)
}

/// Whether something can be asked about the thread: its agent answers beside
/// it, and there is something to ask about.
pub(crate) fn can_ask(model: &Model, about: ThreadId) -> bool {
    let thread = model.threads.get(&about);
    thread.is_some_and(|of| {
        of.parent.is_none() && of.begun() && of.desk.setup.agent.can(Ability::AskOnSide)
    })
}

/// The title of the thread that `id` is about, where it is such a tab.
pub(crate) fn about(model: &Model, id: ThreadId) -> Option<SharedString> {
    let side = model.threads.get(&id).filter(|of| of.is_side_questions())?;
    let about = model.threads.get(&side.works_for()?)?;
    Some(about.title.clone())
}

#[cfg(test)]
mod tests;
