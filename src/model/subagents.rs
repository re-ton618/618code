//! The agents that a thread's agent hands work to. Each is a [`Thread`] of
//! its own, so that its tab is drawn, scrolled and streamed into as any
//! other; what makes it another thing is its [`Parent`]. It is in none of
//! the user's lists and counts, nothing of it is kept for the next run, and
//! what is asked of it goes to the agent of the thread it works for. Those
//! that it hands work to in turn are that thread's too: they are one flat
//! list, which goes as the thread is archived.
//!
//! What one says is only told while its tab is open: it is asked for as the
//! tab first shows, and let go of as it closes.

use nsh_core::prelude::SharedString;

use super::chat;
use super::conversation::Conversation;
use super::tabs::Kind;
use super::thread::{Desk, Draft, Known, Thread};
use super::threads::order;
use super::{Effect, Millis, Model, Reach, Status, ThreadId};
use crate::agent::{Command, Event, News, Permission, Spent, SubagentOrder, Task};
use crate::plain;

/// How long after one ended its thread's agent has surely taken in what came
/// of it: OMP wakes it after a second.
pub(crate) const TAKEN_IN: Millis = 3_000;

/// Whether the subagents of a thread still need its agent's process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Busy {
    Working,
    /// The last one ended, and until then its thread's agent may not know.
    Until(Millis),
    No,
}

/// Whom one works for, and at what.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parent {
    pub(crate) thread: ThreadId,
    /// It has the questions about the thread ([`super::side_questions`]), and is no
    /// agent: the rest is empty then.
    pub(super) side_questions: bool,
    /// What the thread's agent calls it.
    name: SharedString,
    pub(crate) task: Task,
    /// Why it did not get the message that is back in its field.
    pub(crate) refused: Option<SharedString>,
}

impl Parent {
    pub(super) fn side_questions(about: ThreadId) -> Self {
        Self {
            thread: about,
            side_questions: true,
            name: SharedString::default(),
            task: Task::default(),
            refused: None,
        }
    }

    /// One that a phone was told of, which only shows that it is there.
    pub(super) fn told(thread: ThreadId, task: Task) -> Self {
        Self {
            thread,
            side_questions: false,
            name: SharedString::default(),
            task,
            refused: None,
        }
    }

    /// Tells it `what`, by way of the thread's agent.
    pub(super) fn order(&self, what: SubagentOrder) -> Effect {
        let command = Command::Subagent {
            name: self.name.clone(),
            order: what,
        };
        order(self.thread, command)
    }
}

impl Model {
    /// Takes in what the agent of `parent` told of the one it calls `name`.
    pub(super) fn subagent_told(
        &mut self,
        at: Millis,
        parent: ThreadId,
        name: SharedString,
        news: News,
    ) -> Reach {
        let known = self.threads.values().find(|thread| {
            let of = thread.parent.as_ref();
            of.is_some_and(|of| of.thread == parent && of.name == name)
        });
        let id = match known {
            Some(thread) => thread.id,
            None => self.add_subagent(at, parent, name),
        };
        let Some(thread) = self.threads.get_mut(&id) else {
            return Reach::Nothing;
        };
        match news {
            News::Began => thread.woke(at),
            News::Tasked(task) => {
                if let Some(parent) = &mut thread.parent {
                    parent.task = task;
                }
            }
            News::Told(text) => {
                // One that ended meanwhile never read it, and what is still to
                // be read of a conversation has it.
                if thread.status.in_turn() && thread.known == Known::Whole {
                    thread.prompted(at, text, Vec::new());
                    thread.view.scroll = chat::Scroll::default();
                }
            }
            News::Refused { text, why } => {
                let refused = Draft {
                    text: text.to_string(),
                    ..Draft::default()
                };
                let typed = std::mem::take(&mut thread.desk.draft);
                thread.desk.draft = Draft::join([refused], typed);
                if let Some(parent) = &mut thread.parent {
                    parent.refused = Some(why);
                }
            }
            News::Used => return Reach::Nothing,
            News::Did(event) => match *event {
                Event::Remembered(past) if thread.known == Known::Reading => {
                    // Whether it works is known already.
                    let (status, doing) = (thread.status, thread.doing.clone());
                    let began = thread.turn_began;
                    thread.remember(past);
                    (thread.status, thread.doing) = (status, doing);
                    thread.turn_began = began;
                }
                event if thread.status.in_turn() => return thread.apply(at, event),
                _ => return Reach::Nothing,
            },
        }
        Reach::Model
    }

    /// One that `parent` just handed work to. It runs as that does.
    fn add_subagent(&mut self, at: Millis, parent: ThreadId, name: SharedString) -> ThreadId {
        let id = ThreadId(self.next_thread);
        self.next_thread += 1;
        let of = &self.threads[&parent].desk;
        let desk = Desk {
            draft: Draft::default(),
            setup: of.setup.clone(),
            project: of.project,
        };
        let mut thread = Thread::new(id, desk, at);
        thread.title = name.clone();
        thread.known = Known::Unread;
        thread.parent = Some(Parent {
            thread: parent,
            side_questions: false,
            name,
            task: Task::default(),
            refused: None,
        });
        self.threads.insert(id, thread);
        id
    }

    /// Sends what is typed for `id`, if that is one of them.
    pub(super) fn tell(&mut self, id: ThreadId) -> Option<Effect> {
        let thread = self.threads.get_mut(&id)?;
        let parent = thread
            .parent
            .as_mut()
            .filter(|parent| !parent.side_questions)?;
        parent.refused = None;
        let text = thread.desk.draft.take().whole().into_owned();
        Some(parent.order(SubagentOrder::Tell(text.into())))
    }

    /// Lets go of what was said in those whose tab closed.
    pub(super) fn leave_closed(&mut self) -> Vec<Effect> {
        let windows = &self.windows;
        let mut effects = Vec::new();
        for (&id, thread) in &mut self.threads {
            if let Some(parent) = &thread.parent
                && !parent.side_questions
                && thread.known != Known::Unread
                && windows.window_of(Kind::Thread(id)).is_none()
            {
                effects.push(parent.order(SubagentOrder::Leave));
                thread.known = Known::Unread;
                thread.conversation = Conversation::default();
                thread.spent = Spent::default();
                thread.view = chat::View::default();
                thread.desk.draft.recalled = None;
            }
        }
        effects
    }

    /// Those of a thread that is archived go with it, and so do the questions
    /// about it.
    pub(super) fn drop_subagents(&mut self, parent: ThreadId) -> Vec<Effect> {
        let mut effects = Vec::new();
        let all = self.threads.values();
        let all = all.filter(|thread| thread.works_for() == Some(parent));
        let all: Vec<ThreadId> = all.map(|thread| thread.id).collect();
        for id in all {
            self.threads.remove(&id);
            effects.extend(self.close_everywhere(Kind::Thread(id)));
        }
        effects
    }
}

// Selects.

fn all_of(model: &Model, parent: ThreadId) -> impl Iterator<Item = &Thread> {
    let all = model.threads.values();
    all.filter(move |thread| thread.works_for() == Some(parent) && !thread.is_side_questions())
}

/// Those of a thread: the ones that work first, each as they began.
pub(crate) fn of(model: &Model, parent: ThreadId) -> Vec<ThreadId> {
    let mut all: Vec<&Thread> = all_of(model, parent).collect();
    all.sort_by_key(|thread| !thread.status.in_turn());
    all.into_iter().map(|thread| thread.id).collect()
}

/// How many a thread has, and how many of them work.
pub(crate) fn counts(model: &Model, parent: ThreadId) -> (usize, usize) {
    all_of(model, parent).fold((0, 0), |(count, work), thread| {
        (count + 1, work + usize::from(thread.status.in_turn()))
    })
}

/// Whether those of a thread are done, and what came of it is taken in.
pub(super) fn busy(model: &Model, parent: ThreadId, now: Millis) -> Busy {
    let mut until = now;
    for thread in all_of(model, parent) {
        if thread.status.in_turn() {
            return Busy::Working;
        }
        until = until.max(thread.changed_at + TAKEN_IN);
    }
    if until > now {
        Busy::Until(until)
    } else {
        Busy::No
    }
}

/// Whether what is to be sent in the thread waits for its subagents.
pub(crate) fn waited_for(model: &Model, parent: ThreadId) -> bool {
    let thread = model.threads.get(&parent);
    thread.is_some_and(|thread| !thread.queue.is_empty() && thread.can_go_on())
}

/// The user's own thread that `id` is, or works for.
pub(crate) fn top(model: &Model, id: ThreadId) -> ThreadId {
    let thread = model.threads.get(&id);
    thread.and_then(Thread::works_for).unwrap_or(id)
}

/// What one of them is to do.
pub(crate) fn task(model: &Model, id: ThreadId) -> Task {
    let parent = model.threads.get(&id).and_then(|of| of.parent.as_ref());
    parent.map(|of| of.task.clone()).unwrap_or_default()
}

/// The same in a line: the few words there are for it, or the first of its
/// own lines that is no title.
pub(crate) fn task_line(model: &Model, id: ThreadId) -> SharedString {
    let Task { about, whole } = task(model, id);
    if !about.is_empty() {
        return about;
    }
    let mut lines = whole.lines().map(str::trim);
    let first = lines.find(|line| !line.is_empty() && !line.starts_with('#'));
    plain::unmarked(first.unwrap_or(&whole))
}

/// Why one of them did not get what is in its field.
pub(crate) fn refused(model: &Model, id: ThreadId) -> Option<SharedString> {
    model.threads.get(&id)?.parent.as_ref()?.refused.clone()
}

/// What the agent of a thread still has of an access that was taken from it:
/// what it had, for as long as something works with that.
pub(crate) fn outlived(model: &Model, id: ThreadId) -> Option<Permission> {
    let thread = model.threads.get(&id)?;
    let (given, _) = thread.runs_with.filter(|_| thread.outlives)?;
    (given > thread.desk.setup.permission).then_some(given)
}

/// How one that no longer works ended, in a word.
pub(crate) fn ended(model: &Model, id: ThreadId) -> Option<SharedString> {
    let thread = model.threads.get(&id)?;
    match thread.status {
        status if status.in_turn() => None,
        status @ Status::Failed { .. } => Some(status.label().into()),
        _ => Some(thread.doing.clone()),
    }
}
