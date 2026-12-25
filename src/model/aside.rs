//! Threads the user put out of the way. One that is settled is done with: it
//! is back as soon as something new happens in it. One that is snoozed is
//! gone until a time, or until it needs the user or fails. Neither is in the
//! lists, the counts and what Capri is told, which all go by
//! [`Thread::is_listed`]; the work in them goes on. An archived one is gone
//! for good, unless the user restores it.
//!
//! All three are done by hand alone, close the thread's tabs, and are on a
//! shelf at the end of the sidebar ([`Shelf`]), where the way back is. What
//! the user says in a thread brings it back too.
//!
//! A snooze is until a time of day, so it is kept and ends by the system's
//! clock and not by the app's: 8:00 is still 8:00 after that was set anew
//! ([`super::clock`]) and in the next run.

pub(crate) mod times;

use std::cmp::Reverse;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::tabs::Kind;
use super::thread::{Abreast, Known, Thread};
use super::{Effect, EntryId, Millis, Model, Outcome, Reach, ThreadId, WindowId};
use super::{chrome, phones, side_questions, subagents};
use crate::agent::{Event, TurnOutcome};

/// The most threads a shelf lists: a search finds the others.
const MOST: usize = 100;

/// Why a thread that is not archived is out of the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Aside {
    Settled,
    /// Until this time, in milliseconds of the system's clock.
    Snoozed(Millis),
}

impl Aside {
    /// Whether that was only until `clock`, the system's, or before.
    pub(super) fn is_over(self, clock: Millis) -> bool {
        matches!(self, Self::Snoozed(until) if until <= clock)
    }
}

/// What is new in a thread, as far as that may bring it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum News {
    /// The user said something in it.
    Said,
    /// It needs the user, or failed.
    Needs,
    /// A turn began by itself, or ended.
    Goes,
}

impl News {
    /// What `event`, told during a turn, is of that.
    pub(super) fn of(event: &Event) -> Option<Self> {
        match event {
            Event::ApprovalAsked(_)
            | Event::QuestionAsked(_)
            | Event::TurnEnded(TurnOutcome::Failed(_)) => Some(Self::Needs),
            Event::TurnEnded(_) => Some(Self::Goes),
            _ => None,
        }
    }
}

impl Thread {
    /// Whether it is among those the user has before them: one of their own
    /// that is not out of the way.
    pub(crate) fn is_listed(&self) -> bool {
        self.parent.is_none() && !self.archived && self.aside.is_none()
    }

    /// Brings it back, if `news` is a reason to; what is to be done then.
    pub(super) fn hears(&mut self, news: News) -> Option<Effect> {
        let back = match self.aside? {
            Aside::Settled => true,
            Aside::Snoozed(_) => news != News::Goes,
        };
        back.then(|| {
            self.aside = None;
            Effect::SaveWork
        })
    }
}

/// What there was to see of a thread as the user began to put it away: what
/// it asked, and whether it was at work. What it asks after that is not to
/// go out of sight with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Seen {
    asked: Option<EntryId>,
    works: bool,
}

impl Seen {
    fn of(thread: &Thread) -> Self {
        let waits = thread.status.awaits_user();
        Self {
            asked: waits.then(|| thread.awaited()).flatten(),
            works: thread.status.in_turn(),
        }
    }

    /// Whether the thread asked something since, or failed.
    fn is_past(self, thread: &Thread) -> bool {
        Self::of(thread).asked > self.asked || self.works && thread.status.failed()
    }
}

/// A list of threads that are out of the way, in the order they are at the
/// end of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Shelf {
    Snoozed,
    Settled,
    Archived,
}

impl Shelf {
    pub(crate) const ALL: [Self; 3] = [Self::Snoozed, Self::Settled, Self::Archived];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Snoozed => "Snoozed",
            Self::Settled => "Settled",
            Self::Archived => "Archived",
        }
    }

    /// The one a thread of the user's is on.
    fn of(thread: &Thread) -> Option<Self> {
        if thread.archived {
            return Some(Self::Archived);
        }
        Some(match thread.aside? {
            Aside::Settled => Self::Settled,
            Aside::Snoozed(_) => Self::Snoozed,
        })
    }
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The shelves whose threads the sidebar lists.
    unfolded: BTreeSet<Shelf>,
    /// The thread the user picks a time for, and in which window.
    picking: Option<(WindowId, ThreadId, Seen)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Neither is done to one that needs the user since it was [`Seen`] so.
    Settled(ThreadId, Seen),
    /// Until this time of the system's clock.
    Snoozed(ThreadId, Millis, Seen),
    /// The user wants it in the lists again, wherever it is.
    BroughtBack(ThreadId),
    /// A time of the user's own is to be picked, in this window.
    Picking(WindowId, ThreadId, Seen),
    PickingEnded,
    /// The system's clock is here, and some snooze is over.
    Due(Millis),
    /// The shelf's header was pressed: it unfolds, or folds.
    ShelfPressed(Shelf),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Settled(id, seen) => model.put_aside(now, id, Aside::Settled, seen),
        Message::Snoozed(id, until, seen) => model.put_aside(now, id, Aside::Snoozed(until), seen),
        Message::BroughtBack(id) => {
            model.news.is_known(id);
            let mut effects = model.bring_back(id);
            if let Some(thread) = model.threads.get_mut(&id) {
                let aside = thread.aside.take();
                effects.extend(aside.map(|_| Effect::SaveWork));
            }
            effects.into()
        }
        Message::Picking(window, id, seen) => {
            model.aside.picking = Some((window, id, seen));
            Reach::Model.into()
        }
        Message::PickingEnded => {
            model.aside.picking = None;
            Reach::Model.into()
        }
        Message::Due(clock) => {
            for thread in model.threads.values_mut() {
                thread.aside = thread.aside.filter(|of| !of.is_over(clock));
            }
            vec![Effect::SaveWork].into()
        }
        Message::ShelfPressed(shelf) => {
            if !model.aside.unfolded.remove(&shelf) {
                model.aside.unfolded.insert(shelf);
            }
            Reach::Model.into()
        }
    }
}

impl Model {
    /// Its tabs close, and those of its subagents and of the questions about
    /// it: they are a part of it.
    fn put_aside(&mut self, now: Millis, id: ThreadId, why: Aside, seen: Seen) -> Outcome {
        let can = |thread: &&mut Thread| {
            thread.parent.is_none() && !thread.archived && !seen.is_past(thread)
        };
        let Some(thread) = self.threads.get_mut(&id).filter(can) else {
            return Reach::Nothing.into();
        };
        self.aside.picking = None;
        thread.aside = Some(why);
        thread.aside_at = now;
        let mut effects = vec![Effect::SaveWork];
        for of in subagents::of(self, id)
            .into_iter()
            .chain(side_questions::of(self, id))
        {
            effects.extend(self.close_everywhere(Kind::Thread(of)));
        }
        effects.extend(self.close_everywhere(Kind::Thread(id)));
        effects.into()
    }

    /// An archived thread is in the lists again, as the one used last. No tab
    /// opens. One that is only out of the way stays there.
    pub(super) fn bring_back(&mut self, id: ThreadId) -> Vec<Effect> {
        let archived = self.threads.get_mut(&id).filter(|thread| thread.archived);
        let Some(thread) = archived else {
            return Vec::new();
        };
        thread.archived = false;
        // Its agent left, and will not tell what it was asked for.
        if thread.known == Known::Reading {
            thread.known = Known::Unread;
        }
        thread.abreast = Abreast::Unsure;
        self.recent.retain(|&other| other != id);
        self.recent.insert(0, id);
        // On a phone it may be before the user already.
        let is_read = thread.known != Known::Unread;
        let reads = phones::looked_at(self).any(|at| at == id) && !is_read;
        let reads = reads.then(|| self.read(id)).flatten();
        reads.into_iter().chain([Effect::SaveWork]).collect()
    }
}

// Selects.

/// Whether a snooze ended by `clock`, the system's.
pub(crate) fn is_due(model: &Model, clock: Millis) -> bool {
    let mut aside = model.threads.values().filter_map(|thread| thread.aside);
    aside.any(|of| of.is_over(clock))
}

/// Why the thread is out of the way, while it is.
pub(crate) fn shelf_of(model: &Model, id: ThreadId) -> Option<Shelf> {
    model.threads.get(&id).and_then(Shelf::of)
}

/// Until when the thread is snoozed, in the system's time.
pub(crate) fn snoozed_until(model: &Model, id: ThreadId) -> Option<Millis> {
    match model.threads.get(&id)?.aside? {
        Aside::Snoozed(until) => Some(until),
        Aside::Settled => None,
    }
}

/// When the thread was put out of the way.
pub(crate) fn since(model: &Model, id: ThreadId) -> Millis {
    model.threads.get(&id).map_or(0, |thread| thread.aside_at)
}

/// What there is to see of the thread now, for [`Message::Settled`] and the
/// like.
pub(crate) fn seen(model: &Model, id: ThreadId) -> Seen {
    model.threads.get(&id).map(Seen::of).unwrap_or_default()
}

/// Whether the thread needs the user since then, and stays.
pub(crate) fn stays(model: &Model, id: ThreadId, seen: Seen) -> bool {
    let thread = model.threads.get(&id);
    thread.is_some_and(|thread| seen.is_past(thread))
}

/// The thread a time is picked for in `window`, and as what it was seen.
pub(crate) fn picking(model: &Model, window: WindowId) -> Option<(ThreadId, Seen)> {
    let (at, thread, seen) = model.aside.picking?;
    (at == window).then_some((thread, seen))
}

/// Whether every thread there is, and there are some, is out of the way.
pub(crate) fn all_are(model: &Model) -> bool {
    !model.threads.is_empty() && !model.threads.values().any(Thread::is_listed)
}

/// The threads used last that are not out of the way.
pub(crate) fn recent(model: &Model) -> impl Iterator<Item = ThreadId> {
    let listed = |id: &ThreadId| model.threads.get(id).is_some_and(Thread::is_listed);
    model.recent.iter().copied().filter(listed)
}

/// A shelf as the sidebar shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Shelved {
    /// How many are on it or, while something is searched for, were found.
    pub(crate) count: usize,
    /// How many of those wait for the user, while it is folded: nothing else
    /// tells of what they had asked before.
    pub(crate) waiting: usize,
    pub(crate) folded: bool,
    /// The ones to list.
    pub(crate) threads: Vec<ThreadId>,
}

/// The threads on `shelf`, as they were begun.
pub(super) fn on_shelf(model: &Model, shelf: Shelf) -> impl Iterator<Item = &Thread> {
    let own = model.threads.values().filter(|of| of.parent.is_none());
    own.filter(move |of| Shelf::of(of) == Some(shelf))
}

/// What is on `shelf` in the sidebar of `window`: the next to be back first,
/// else the last put there. A search looks into it, folded or not.
pub(crate) fn shelved(model: &Model, window: WindowId, shelf: Shelf) -> Shelved {
    let query = chrome::query(model, window);
    let mut on_it: Vec<_> = on_shelf(model, shelf).collect();
    on_it.retain(|thread| {
        let finds = |query| chrome::matches(model, thread.id, query);
        query.as_deref().is_none_or(finds)
    });
    let count = on_it.len();
    let folded = query.is_none() && !model.aside.unfolded.contains(&shelf);
    let mut waiting = 0;
    if folded {
        let waits = |thread: &&&Thread| thread.status.awaits_user();
        waiting = on_it.iter().filter(waits).count();
        on_it.clear();
    }
    on_it.sort_by_key(|thread| {
        let until = match thread.aside {
            Some(Aside::Snoozed(until)) => until,
            _ => 0,
        };
        (until, Reverse(thread.aside_at), thread.id)
    });
    on_it.truncate(MOST);
    Shelved {
        count,
        waiting,
        folded,
        threads: on_it.into_iter().map(|thread| thread.id).collect(),
    }
}
