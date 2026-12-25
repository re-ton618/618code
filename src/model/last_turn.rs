//! What the last turn of each thread changed in its folder. That is told by
//! how the folder was as the turn began and as it ended, noted aside
//! ([`crate::git::noted`]), so it does not matter by what an agent changed a
//! file, nor whether it committed that.
//!
//! - The last turn is the one that goes on, while one does. As it ends, what
//!   it changed stays as it was then: later changes are not of it.
//! - A turn of a message begins as that is sent. One the agent begins by
//!   itself begins where the one before it ended, if that is noted or about
//!   to be: what it left at work meanwhile is what woke it.
//! - No turn waits for its note. If the agent began to change something
//!   before that was there, the turn is [`LastTurn::late`], and says so.
//! - What another thread, or the user, changes in the folder meanwhile is in
//!   it too, as nothing tells who changed a file. Threads that worked there
//!   at the same time are named ([`LastTurn::beside`]).
//! - A turn that was cut as the app closed ends as the app opens again. So
//!   does one whose end was not noted by then. An end that could not be noted
//!   stays unknown.
//!
//! One turn is kept of a thread, in a place of its own, which goes as the
//! next one begins or the thread is archived.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::clock::moved;
use super::conversation::EntryKind;
use super::folders::is_within;
use super::{Effect, Millis, Model, Outcome, Reach, Thread, ThreadId, select, subagents};
use crate::agent::{Tool, TurnOutcome};
use crate::git::Status;

/// What a thread shows that had no turn since the app keeps them.
const NONE: &str = "No turn to show yet. What changes is noted from the next one on.";
/// What one shows whose last turn went as it was archived.
const REMOVED: &str =
    "Archiving this thread removed its last turn. What changes is noted from the next one on.";

/// How the folder was at one end of a turn.
#[derive(Debug, Clone, PartialEq)]
enum Side {
    /// It is to be noted once the one before it is.
    Waits,
    /// It is being noted, under this number.
    Asked(u32),
    Is(SharedString),
    /// It is not known, and why.
    Lost(SharedString),
}

#[derive(Debug, Clone, PartialEq)]
struct Moment {
    at: Millis,
    side: Side,
}

#[derive(Debug)]
struct LastTurn {
    /// Which of the thread's in this run it is; none of an earlier run's.
    number: Option<u32>,
    /// The name of the place it is noted in.
    place: SharedString,
    began: Moment,
    /// None while it goes on.
    ended: Option<Moment>,
    /// The agent may have changed something before how it began was noted.
    late: bool,
    /// The app closed before it noted the end, and only the next run did.
    cut: bool,
    /// When it ended, where only that was kept.
    ended_at: Option<Millis>,
    /// The threads that worked in the same folder at the same time.
    beside: Vec<ThreadId>,
    /// Those that did since it ended, where a turn may go on from there.
    since: Vec<ThreadId>,
    /// What it changed, and by what notes that was found.
    found: Option<(Noted, Result<Rc<Status>, SharedString>)>,
    /// The one before, while the agent may still refuse this one: it is the
    /// last then.
    before: Option<Box<Self>>,
}

/// What was noted of a turn: how the folder was as it began and, unless it
/// goes on, as it ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Noted {
    pub(crate) place: SharedString,
    pub(crate) began: SharedString,
    pub(crate) ended: Option<SharedString>,
}

/// The last turn as it is kept for the next run, its times in milliseconds
/// of the system's clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedTurn {
    place: String,
    began_at: i64,
    began: String,
    /// None where the turn went on.
    #[serde(default)]
    ended_at: Option<i64>,
    /// None where that was not noted.
    #[serde(default)]
    ended: Option<String>,
    /// Why it never will be.
    #[serde(default)]
    lost: Option<String>,
    #[serde(default)]
    late: bool,
    #[serde(default)]
    cut: bool,
    #[serde(default)]
    beside: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct State {
    turns: BTreeMap<ThreadId, LastTurn>,
    /// The threads whose last one went as they were archived.
    removed: BTreeSet<ThreadId>,
    /// When the app started: no other run has places of the same name.
    epoch: Millis,
    /// The number of the next note, and of the next place.
    next: u32,
}

/// Asks the store to note how a folder is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Note {
    pub(crate) thread: ThreadId,
    pub(crate) number: u32,
    pub(crate) place: SharedString,
    pub(crate) folder: SharedString,
    /// The one it follows in its place; none where that is new.
    pub(crate) before: Option<SharedString>,
    /// The agent was cut off, and what it ran may need a moment to end.
    pub(crate) settles: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// What came of a [`Note`].
    Noted {
        thread: ThreadId,
        number: u32,
        place: SharedString,
        noted: Result<SharedString, SharedString>,
    },
}

/// What became of a thread's turn since this was last asked.
#[derive(Debug, Clone, Copy)]
enum Step {
    Began,
    WasLate,
    Ended,
    /// The agent took no message: there was none.
    NeverWas,
    /// The thread is there no more.
    Gone,
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let Message::Noted {
        thread,
        number,
        place,
        noted,
    } = message;
    let turns = &mut model.last_turns.turns;
    let turn = turns.get_mut(&thread).filter(|turn| turn.place == place);
    let Some(turn) = turn else {
        // It was forgotten while this was noted.
        return Outcome {
            reach: Reach::Nothing,
            effects: vec![Effect::ForgetTurn(place)],
        };
    };
    let mut effects = vec![Effect::SaveWork];
    let sides = [Some(&mut turn.began), turn.ended.as_mut()];
    let asked = |moment: &&mut Moment| moment.side == Side::Asked(number);
    if let Some(moment) = sides.into_iter().flatten().find(asked) {
        moment.side = match noted {
            Ok(tree) => Side::Is(tree),
            Err(why) => Side::Lost(why),
        };
    }
    match (&turn.began.side, &mut turn.ended) {
        (Side::Lost(why), ended) => {
            if let Some(ended) = ended {
                ended.side = Side::Lost(why.clone());
            }
            effects.push(Effect::ForgetTurn(place));
        }
        // It ended before how it began was noted, which had to come first.
        (Side::Is(_), Some(ended)) if ended.side == Side::Waits => {
            effects.extend(model.note_end(thread));
        }
        _ => {}
    }
    let project = model.threads.get(&thread).map(|of| of.desk.project);
    effects.extend(project.and_then(|project| model.look_at(project)));
    effects.into()
}

impl LastTurn {
    /// Nothing of it is to be kept, nor of the one before.
    fn forgotten(self) -> impl Iterator<Item = Effect> {
        let before = self.before.map(|before| before.place);
        let places = [self.place].into_iter().chain(before);
        places.map(Effect::ForgetTurn)
    }

    fn noted(&self) -> Option<Result<Noted, SharedString>> {
        let of = |side: &Side| match side {
            Side::Waits | Side::Asked(_) => None,
            Side::Is(tree) => Some(Ok(tree.clone())),
            Side::Lost(why) => Some(Err(why.clone())),
        };
        let began = match of(&self.began.side)? {
            Ok(began) => began,
            Err(why) => return Some(Err(why)),
        };
        let ended = match &self.ended {
            Some(ended) => match of(&ended.side)? {
                Ok(ended) => Some(ended),
                Err(why) => return Some(Err(why)),
            },
            None => None,
        };
        Some(Ok(Noted {
            place: self.place.clone(),
            began,
            ended,
        }))
    }

    /// What became of it, where `thread` is as it is now.
    fn step(&self, thread: &Thread) -> Option<Step> {
        if !thread.status.in_turn() {
            let never_was = thread.may_be_refused() && self.number > Some(thread.turns_begun);
            let step = if never_was {
                Step::NeverWas
            } else {
                Step::Ended
            };
            return self.ended.is_none().then_some(step);
        }
        if self.number != Some(thread.turns_begun) {
            return Some(Step::Began);
        }
        let unknown = matches!(self.began.side, Side::Waits | Side::Asked(_)) && !self.late;
        (unknown && has_changed_files(thread)).then_some(Step::WasLate)
    }
}

/// Whether the agent began something in this turn that may change files.
fn has_changed_files(thread: &Thread) -> bool {
    let entries = thread
        .conversation
        .iter()
        .rev()
        .map(|(_, entry)| &entry.kind);
    entries
        .take_while(|kind| !matches!(kind, EntryKind::TurnEnd { .. }))
        .any(|kind| matches!(kind, EntryKind::Tool(of) if Tool::changes_files(&of.tool)))
}

impl State {
    /// As the last run left it. `epoch` is when the app started, in
    /// milliseconds of the system's clock.
    pub(super) fn restored<'a>(
        epoch: Millis,
        saved: impl Iterator<Item = (ThreadId, &'a SavedTurn)>,
        removed: impl Iterator<Item = ThreadId>,
    ) -> Self {
        let text = |text: &String| SharedString::from(text.clone());
        let turn = |(thread, of): (ThreadId, &SavedTurn)| {
            let ended_at = of.ended_at.map(|at| at - epoch);
            let side = match (&of.ended, &of.lost) {
                (Some(tree), _) => Some(Side::Is(text(tree))),
                (None, Some(why)) => Some(Side::Lost(text(why))),
                (None, None) => None,
            };
            let ended = ended_at.zip(side).map(|(at, side)| Moment { at, side });
            let turn = LastTurn {
                number: None,
                place: text(&of.place),
                began: Moment {
                    at: of.began_at - epoch,
                    side: Side::Is(text(&of.began)),
                },
                ended,
                late: of.late,
                cut: of.cut,
                ended_at,
                beside: of.beside.iter().copied().map(ThreadId).collect(),
                since: Vec::new(),
                found: None,
                before: None,
            };
            (thread, turn)
        };
        Self {
            turns: saved.map(turn).collect(),
            removed: removed.collect(),
            epoch,
            next: 0,
        }
    }

    /// All there is of the thread that a save keeps, and by what number. More may
    /// be known in this run: what git is still asked, and what was found.
    #[cfg(test)]
    pub(super) fn whole(&self, thread: ThreadId) -> String {
        let kept = self.saved(thread, 0);
        let number = kept
            .as_ref()
            .and(self.turns.get(&thread))
            .map(|of| of.number);
        format!("{:?}", (kept, number, self.is_removed(thread)))
    }

    /// The turns of the thread are counted anew: its last one is as of an earlier
    /// run.
    pub(super) fn count_anew(&mut self, thread: ThreadId) {
        if let Some(turn) = self.turns.get_mut(&thread) {
            turn.number = None;
        }
    }

    /// The system's clock was set `by` this much later ([`super::clock`]).
    pub(super) fn clock_set(&mut self, by: Millis) {
        for turn in self.turns.values_mut() {
            let ended = turn.ended.as_mut().map(|ended| &mut ended.at);
            let times = [Some(&mut turn.began.at), ended, turn.ended_at.as_mut()];
            for at in times.into_iter().flatten() {
                *at = moved(*at, by);
            }
        }
    }

    /// The thread's, as it is to be kept.
    pub(super) fn saved(&self, thread: ThreadId, epoch: Millis) -> Option<SavedTurn> {
        let turn = self.turns.get(&thread)?;
        let Side::Is(began) = &turn.began.side else {
            return None;
        };
        let ended = turn.ended.as_ref();
        let (tree, lost) = match ended.map(|ended| &ended.side) {
            Some(Side::Is(tree)) => (Some(tree.to_string()), None),
            Some(Side::Lost(why)) => (None, Some(why.to_string())),
            _ => (None, None),
        };
        Some(SavedTurn {
            place: turn.place.to_string(),
            began_at: turn.began.at + epoch,
            began: began.to_string(),
            ended_at: ended.map(|ended| ended.at + epoch),
            ended: tree,
            lost,
            late: turn.late,
            cut: turn.cut,
            beside: turn.beside.iter().map(|thread| thread.0).collect(),
        })
    }

    /// Whether the thread's went as it was archived, and there was none since.
    pub(super) fn is_removed(&self, thread: ThreadId) -> bool {
        self.removed.contains(&thread)
    }

    /// Why there is none of the thread.
    fn why_none(&self, thread: ThreadId) -> SharedString {
        if self.is_removed(thread) {
            REMOVED.into()
        } else {
            NONE.into()
        }
    }

    /// Takes in what a turn changed, unless it is another by now; whether
    /// that is news.
    pub(super) fn take(
        &mut self,
        thread: ThreadId,
        noted: Noted,
        status: Result<Status, SharedString>,
    ) -> bool {
        let Some(turn) = self.turns.get_mut(&thread) else {
            return false;
        };
        if turn.noted() != Some(Ok(noted.clone())) {
            return false;
        }
        let same = match (&turn.found, &status) {
            (Some((_, Ok(old))), Ok(new)) => **old == *new,
            (Some((_, Err(old))), Err(new)) => old == new,
            _ => false,
        };
        if same {
            // What it was found by may be news, and is nobody's to see.
            turn.found.as_mut().expect("it is the same").0 = noted;
        } else {
            turn.found = Some((noted, status.map(Rc::new)));
        }
        !same
    }

    fn next(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
}

impl Model {
    /// Follows which turns began and ended since this was last called: what
    /// is to be noted of them and forgotten, or none where nothing did.
    pub(crate) fn follow_turns(&mut self, now: Millis) -> Option<Vec<Effect>> {
        let turns = &self.last_turns.turns;
        let is_gone = |id: &ThreadId| self.threads.get(id).is_none_or(|of| of.archived);
        let gone = turns.keys().copied().filter(is_gone);
        let steps = select::own(self).filter_map(|thread| {
            let step = match turns.get(&thread.id) {
                Some(turn) => turn.step(thread),
                None => thread.status.in_turn().then_some(Step::Began),
            };
            Some((thread.id, step?))
        });
        let steps: Vec<_> = gone.map(|id| (id, Step::Gone)).chain(steps).collect();
        if steps.is_empty() {
            return None;
        }
        let mut effects = Vec::new();
        for (id, step) in steps {
            match step {
                Step::Began => effects.extend(self.turn_began(now, id)),
                Step::Ended => effects.extend(self.turn_ended(now, id)),
                Step::WasLate => {
                    if let Some(turn) = self.last_turns.turns.get_mut(&id) {
                        turn.late = true;
                    }
                }
                Step::NeverWas => {
                    let turns = &mut self.last_turns.turns;
                    if let Some(turn) = turns.remove(&id) {
                        effects.push(Effect::ForgetTurn(turn.place));
                        turns.extend(turn.before.map(|before| (id, *before)));
                    }
                }
                Step::Gone => {
                    let turn = self.last_turns.turns.remove(&id);
                    effects.extend(turn.into_iter().flat_map(LastTurn::forgotten));
                    if self.threads.contains_key(&id) {
                        self.last_turns.removed.insert(id);
                    }
                }
            }
        }
        Some(effects)
    }

    fn turn_began(&mut self, now: Millis, id: ThreadId) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut beside = self.at_work_beside(id);
        let near = self.near(id);
        let (Some(folder), Some(thread)) = (select::folder(self, id), self.threads.get(&id)) else {
            return effects;
        };
        let state = &mut self.last_turns;
        for other in &near {
            if let Some(turn) = state.turns.get_mut(other) {
                let told = if turn.ended.is_none() {
                    &mut turn.beside
                } else {
                    &mut turn.since
                };
                if !told.contains(&id) {
                    told.push(id);
                }
            }
        }
        let number = thread.turns_begun;
        let mut turn = LastTurn {
            number: Some(number),
            place: SharedString::default(),
            began: Moment {
                at: now,
                side: Side::Asked(0),
            },
            ended: None,
            late: false,
            cut: false,
            ended_at: None,
            beside: Vec::new(),
            since: Vec::new(),
            found: None,
            before: None,
        };
        let mut before = state.turns.remove(&id);
        // What is still being noted would come too late for the one before.
        if thread.may_be_refused() && !thread.woke_by_itself {
            turn.before = before
                .take_if(|before| before.ended.is_some() && before.noted().is_some())
                .map(Box::new);
        }
        let follows = |before: &LastTurn| {
            let end = before.ended.as_ref();
            thread.woke_by_itself
                && before.number.is_some_and(|before| before + 1 == number)
                && end.is_some_and(|end| matches!(end.side, Side::Asked(_) | Side::Is(_)))
        };
        match before {
            Some(before) if follows(&before) => {
                turn.place = before.place;
                let since = before.since.into_iter();
                let more: Vec<_> = since.filter(|of| !beside.contains(of)).collect();
                beside.extend(more);
                turn.began = before.ended.expect("it ended");
            }
            before => {
                effects.extend(before.into_iter().flat_map(LastTurn::forgotten));
                let asked = state.next();
                turn.place = format!("{}-{asked}", state.epoch).into();
                turn.began.side = Side::Asked(asked);
                effects.push(Effect::NoteTurn(Note {
                    thread: id,
                    number: asked,
                    place: turn.place.clone(),
                    folder,
                    before: None,
                    settles: false,
                }));
            }
        }
        turn.beside = beside;
        state.removed.remove(&id);
        state.turns.insert(id, turn);
        effects
    }

    fn turn_ended(&mut self, now: Millis, id: ThreadId) -> Vec<Effect> {
        let since = self.at_work_beside(id);
        let Some(turn) = self.last_turns.turns.get_mut(&id) else {
            return Vec::new();
        };
        let forgets = turn
            .before
            .take()
            .map(|before| Effect::ForgetTurn(before.place));
        turn.cut = turn.number.is_none();
        turn.since = since;
        turn.ended = Some(Moment {
            at: turn.ended_at.unwrap_or(now),
            side: match &turn.began.side {
                lost @ Side::Lost(_) => lost.clone(),
                _ => Side::Waits,
            },
        });
        let begun = matches!(turn.began.side, Side::Is(_));
        let notes = begun.then(|| self.note_end(id)).flatten();
        forgets.into_iter().chain(notes).collect()
    }

    /// Notes how the turn ended, which begins with how it began.
    fn note_end(&mut self, id: ThreadId) -> Option<Effect> {
        let folder = select::folder(self, id)?;
        let last = self.threads.get(&id)?.conversation.last();
        let finished = last.is_some_and(|(_, entry)| {
            matches!(
                entry.kind,
                EntryKind::TurnEnd {
                    outcome: TurnOutcome::Finished,
                    ..
                }
            )
        });
        let number = self.last_turns.next();
        let turn = self.last_turns.turns.get_mut(&id)?;
        let Side::Is(began) = &turn.began.side else {
            return None;
        };
        turn.ended.as_mut()?.side = Side::Asked(number);
        Some(Effect::NoteTurn(Note {
            thread: id,
            number,
            place: turn.place.clone(),
            folder,
            before: Some(began.clone()),
            settles: !finished && !turn.cut,
        }))
    }

    /// The other threads whose agents, or the agents those handed work to,
    /// work where this one does.
    fn at_work_beside(&self, id: ThreadId) -> Vec<ThreadId> {
        let mut near = self.near(id);
        near.retain(|other| {
            let works = |of: &Thread| of.status.in_turn();
            self.threads.get(other).is_some_and(works) || subagents::counts(self, *other).1 > 0
        });
        near
    }

    /// The other threads that work where this one does, if they do.
    fn near(&self, id: ThreadId) -> Vec<ThreadId> {
        let Some(folder) = select::folder(self, id) else {
            return Vec::new();
        };
        let meets = |other: ThreadId| {
            let other = select::folder(self, other);
            other.is_some_and(|other| is_within(&other, &folder) || is_within(&folder, &other))
        };
        select::own(self)
            .filter(|other| other.id != id)
            .filter(|other| meets(other.id))
            .map(|other| other.id)
            .collect()
    }
}

// Selects.

/// What there is to say of a thread's last turn, but for what it changed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Told {
    pub(crate) began: Millis,
    /// None while it goes on.
    pub(crate) ended: Option<Millis>,
    /// What the user has to know to read what it changed.
    pub(crate) notes: Vec<SharedString>,
}

pub(crate) fn told(model: &Model, thread: ThreadId) -> Option<Told> {
    let turn = model.last_turns.turns.get(&thread)?;
    let mut notes = Vec::new();
    if turn.cut {
        notes.push(
            "618code closed before it noted how this turn ended. What changed until it was open \
             again is in this too."
                .into(),
        );
    }
    if turn.late {
        notes.push(
            "The agent was at work before it was noted how the folder was. Its first changes \
             may not be in this."
                .into(),
        );
    }
    let title = |id: &ThreadId| model.threads.get(id).map(|thread| thread.title.clone());
    match &turn.beside[..] {
        [] => {}
        [other] => {
            let name = title(other).map_or("Another thread".to_owned(), |title| {
                format!("\u{201c}{title}\u{201d}")
            });
            notes.push(
                format!(
                    "{name} worked in this folder at the same time. What it changed is in this \
                     too."
                )
                .into(),
            );
        }
        others => notes.push(
            format!(
                "{} other threads worked in this folder at the same time. What they changed is \
                 in this too.",
                others.len()
            )
            .into(),
        ),
    }
    Some(Told {
        began: turn.began.at,
        ended: turn.ended.as_ref().map(|ended| ended.at),
        notes,
    })
}

/// Whether the thread's last turn goes on.
pub(crate) fn goes_on(model: &Model, thread: ThreadId) -> bool {
    let turn = model.last_turns.turns.get(&thread);
    turn.is_some_and(|turn| turn.ended.is_none())
}

/// What the thread's last turn changed, or why there is no telling; none
/// until it was looked at.
pub(crate) fn status(model: &Model, thread: ThreadId) -> Option<Result<Rc<Status>, SharedString>> {
    let Some(turn) = model.last_turns.turns.get(&thread) else {
        return Some(Err(model.last_turns.why_none(thread)));
    };
    let lost = match turn.noted() {
        Some(Err(why)) => Some(why),
        _ => None,
    };
    let found = turn.found.as_ref().map(|(_, found)| found.clone());
    let told = lost.map(Err).or(found)?;
    Some(told.map_err(|why| format!("There is no telling what this turn changed. {why}").into()))
}

/// What was noted of the thread's last turn, or why nothing was; none while
/// it is being noted.
pub(super) fn noted(model: &Model, thread: ThreadId) -> Option<Result<Noted, SharedString>> {
    match model.last_turns.turns.get(&thread) {
        Some(turn) => turn.noted(),
        None => Some(Err(model.last_turns.why_none(thread))),
    }
}

/// Whether what it changed is known, and will be the same for good.
pub(super) fn is_settled(model: &Model, thread: ThreadId) -> bool {
    let turn = model.last_turns.turns.get(&thread);
    let found = turn.and_then(|turn| turn.found.as_ref());
    found.is_some_and(|(noted, found)| noted.ended.is_some() && found.is_ok())
}

/// The names of the places that are in use.
pub(crate) fn places(model: &Model) -> Vec<SharedString> {
    let turns = model.last_turns.turns.values();
    let unread = model.unread.places().map(|of| of.to_owned().into());
    turns.map(|turn| turn.place.clone()).chain(unread).collect()
}

#[cfg(test)]
mod tests;
