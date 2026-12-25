//! Finding words within a thread: the strip over its conversation, what is
//! found, and which of that the user went to.
//!
//! Looked through is what was said and done, as the conversation has it:
//! messages, thoughts, summaries, plans, questions, and what tools were called
//! with. What tools printed and read is not: a word is in there by the
//! hundreds, and nobody said it. What is folded away is found too, and
//! unfolds as it is gone to; it folds again as the user goes on elsewhere.
//!
//! While text streams in, only the entry it is in is looked through again
//! ([`follow`]), and the views hear of it only where that finds more or less.
//! With no strip open nothing is done at all.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use nsh_core::prelude::SharedString;

use super::conversation::{Answer, Conversation, Entry, EntryId, EntryKind};
use super::settings::ToolDensity;
use super::tabs::Kind;
use super::thread::Known;
use super::turns::Row;
use super::{Effect, Millis, Model, Outcome, Reach, Thread, ThreadId, WindowId, chat};
use crate::markdown;
use crate::words::{BORDER, Marks, Words, fold};

/// A text of an entry, in the order they are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    /// What a row says it was done to, and more of it.
    Target,
    Note,
    /// The text of the entry, or the stretch of it with this number
    /// ([`markdown::stretches`]).
    Text(u32),
    /// The step of a plan.
    Step(u32),
}

/// Where something was found: what tells it from all others in the thread.
type Spot = (EntryId, Part, usize);

#[derive(Debug, Clone, PartialEq)]
struct Hit {
    entry: EntryId,
    part: Part,
    /// In the text, as it is shown.
    at: Range<usize>,
}

impl Hit {
    fn spot(&self) -> Spot {
        (self.entry, self.part, self.at.start)
    }
}

/// The strip of a thread.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Find {
    query: String,
    /// In their order.
    hits: Vec<Hit>,
    /// The one the user went to, or where that was.
    now: Option<Spot>,
    /// The message to go to, once the thread has it.
    goal: Option<Goal>,
    /// The texts of the entries that were looked through, from the first on,
    /// as words are compared with them: to read them takes much longer than
    /// to look through them, which every letter does.
    read: Vec<Vec<(Part, String)>>,
    /// How many entries there were then.
    known: usize,
    /// How many times the view was sent somewhere, and whether it is still
    /// on its way.
    sent: u32,
    on_its_way: bool,
    unfolded: Unfolded,
    /// The keyboard was in the message box as it opened.
    from_field: bool,
}

/// What was unfolded for the one that was gone to: a turn, by its first
/// entry, and an entry.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Unfolded {
    turn: Option<EntryId>,
    entry: Option<EntryId>,
}

/// A message, as the search of all conversations found it: the one that says
/// this, about then.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Goal {
    pub(super) at: Millis,
    pub(super) text: Arc<str>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Changed(ThreadId, String),
    /// The next one, or the one before; past the last comes the first.
    Stepped(ThreadId, isize),
    /// The view is where it was sent this many times.
    Arrived(ThreadId, u32),
    Closed(ThreadId),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let tools = model.settings.tools;
    let (Message::Changed(id, _)
    | Message::Stepped(id, _)
    | Message::Arrived(id, _)
    | Message::Closed(id)) = message;
    let Some(thread) = model.threads.get_mut(&id) else {
        return Reach::Nothing.into();
    };
    let Some(find) = &mut thread.view.find else {
        return Reach::Nothing.into();
    };
    match message {
        Message::Changed(_, query) => {
            if find.query == query {
                return Reach::Nothing.into();
            }
            find.query = query;
            find.goal = None;
            thread.look(tools);
            Reach::Model.into()
        }
        Message::Stepped(_, by) => {
            if !find.step(by) {
                return Reach::Nothing.into();
            }
            thread.go(tools);
            Reach::Model.into()
        }
        Message::Arrived(_, sent) => {
            find.on_its_way &= find.sent != sent;
            Reach::Nothing.into()
        }
        Message::Closed(_) => {
            let from_field = find.from_field;
            thread.view.find = None;
            let tab = Kind::Thread(id);
            let back = match model.windows.window_of(tab) {
                Some(_) if from_field => Some(Effect::FocusComposer(id)),
                Some(window) => Some(Effect::FocusPane(window, tab)),
                None => None,
            };
            back.into_iter().collect::<Vec<_>>().into()
        }
    }
}

/// Looks through what changed in the threads that have the strip open;
/// whether that found more or less.
pub(super) fn follow(model: &mut Model) -> bool {
    let tools = model.settings.tools;
    let mut found = false;
    for thread in model.threads.values_mut() {
        if thread.view.find.is_some() {
            found |= thread.follow_find(tools);
        }
    }
    found
}

impl Find {
    /// Where the hits of the entry are among all.
    fn of(&self, entry: EntryId) -> Range<usize> {
        let from = self.hits.partition_point(|hit| hit.entry < entry);
        let to = self.hits.partition_point(|hit| hit.entry <= entry);
        from..to
    }

    /// The number of the one the user went to.
    fn at(&self) -> Option<usize> {
        let now = self.now?;
        self.hits.binary_search_by_key(&now, Hit::spot).ok()
    }

    /// Goes by so many; whether there is anywhere to go.
    fn step(&mut self, by: isize) -> bool {
        let count = self.hits.len() as isize;
        if count == 0 {
            return false;
        }
        let to = match self.at() {
            Some(at) => (at as isize + by).rem_euclid(count),
            None if by < 0 => count - 1,
            None => 0,
        };
        self.now = Some(self.hits[to as usize].spot());
        true
    }

    /// Reads the entries that were not yet.
    fn read_on(&mut self, conversation: &Conversation) {
        let new = conversation.iter().skip(self.read.len());
        let texts: Vec<_> = new.map(|(_, entry)| texts(entry)).collect();
        self.read.extend(texts);
        self.known = self.read.len();
    }

    /// Looks through all that was read.
    fn look(&mut self, words: &Words) {
        self.hits.clear();
        for at in 0..self.read.len() {
            let id = EntryId(at as u32);
            self.hits.extend(hits(id, &self.read[at], words));
        }
    }

    /// Looks through the entry anew; whether that finds anything else.
    fn look_at(&mut self, id: EntryId, words: &Words) -> bool {
        let hits: Vec<Hit> = hits(id, &self.read[id.0 as usize], words).collect();
        let of = self.of(id);
        if self.hits[of.clone()] == hits {
            return false;
        }
        self.hits.splice(of, hits);
        true
    }
}

impl Thread {
    /// Looks through all of the conversation, and goes to what is nearest to
    /// where the user is.
    fn look(&mut self, tools: ToolDensity) {
        let Some(find) = &mut self.view.find else {
            return;
        };
        let Some(words) = Words::of(&find.query) else {
            find.hits.clear();
            return;
        };
        find.read_on(&self.conversation);
        find.look(&words);
        let from = find.now.or(match self.view.scroll {
            chat::Scroll::End => None,
            chat::Scroll::At { row, .. } => {
                let (Row::Work(entry) | Row::Entry(entry)) = row;
                Some((entry, Part::Target, 0))
            }
        });
        let last = find.hits.last().map(Hit::spot);
        let next = from.and_then(|from| {
            let next = find.hits.partition_point(|hit| hit.spot() < from);
            find.hits.get(next).map(Hit::spot)
        });
        if let Some(to) = next.or(last) {
            find.now = Some(to);
            self.go(tools);
        }
    }

    /// Unfolds what the one the user went to is in, and sends the view there.
    fn go(&mut self, tools: ToolDensity) {
        self.unfold_found(tools);
        if let Some(find) = &mut self.view.find {
            find.sent += 1;
            find.on_its_way = true;
        }
    }

    fn unfold_found(&mut self, tools: ToolDensity) {
        let Some(find) = &mut self.view.find else {
            return;
        };
        let Some((id, part, _)) = find.now else {
            return;
        };
        let needs = Unfolded {
            turn: folds_in(&self.conversation, id),
            entry: matches!(part, Part::Text(_)).then_some(id),
        };
        let was = std::mem::take(&mut find.unfolded);
        let mut now = Unfolded::default();
        if needs.turn != was.turn
            && let Some(turn) = was.turn
        {
            self.view.unfolded_turns.remove(&turn);
        }
        if let Some(turn) = needs.turn
            && (self.view.unfolded_turns.insert(turn) || was.turn == Some(turn))
        {
            now.turn = Some(turn);
        }
        if needs.entry != was.entry
            && let Some(entry) = was.entry
        {
            self.unfold(entry, false, tools);
        }
        if let Some(entry) = needs.entry
            && (self.unfold(entry, true, tools) || was.entry == Some(entry))
        {
            now.entry = Some(entry);
        }
        if let Some(find) = &mut self.view.find {
            find.unfolded = now;
        }
    }

    /// Unfolds the entry, or folds it; whether it was the other way round.
    fn unfold(&mut self, id: EntryId, unfolded: bool, tools: ToolDensity) -> bool {
        let entry = self.conversation.get(id);
        entry.is_some_and(|entry| self.view.unfold(id, entry, unfolded, tools))
    }

    fn follow_find(&mut self, tools: ToolDensity) -> bool {
        let Some(find) = &mut self.view.find else {
            return false;
        };
        let known = find.known;
        find.known = self.conversation.len();
        let touched = self.conversation.touched().iter().copied();
        let mut found = false;
        match Words::of(&find.query) {
            Some(words) => {
                let read = find.read.len();
                for id in touched.filter(|id| (id.0 as usize) < read) {
                    if let Some(entry) = self.conversation.get(id) {
                        find.read[id.0 as usize] = texts(entry);
                        found |= find.look_at(id, &words);
                    }
                }
                find.read_on(&self.conversation);
                for at in read..find.read.len() {
                    found |= find.look_at(EntryId(at as u32), &words);
                }
            }
            // They are read again once something is looked for.
            None => {
                if let Some(first) = touched.min() {
                    find.read.truncate(first.0 as usize);
                }
            }
        }
        if find.known == known {
            return found;
        }
        if find.goal.is_some() {
            return self.reach_goal(tools) || found;
        }
        // The turn it is in may just have ended, and folded.
        if find.at().is_some() {
            self.unfold_found(tools);
        }
        found
    }

    /// Goes to the message that was to be gone to, once all that was said is
    /// known; whether it did.
    fn reach_goal(&mut self, tools: ToolDensity) -> bool {
        if self.known != Known::Whole {
            return false;
        }
        let Some(find) = &mut self.view.find else {
            return false;
        };
        let Some(goal) = find.goal.take() else {
            return false;
        };
        let far = |entry: &Entry| (entry.at - goal.at).abs();
        let same = self
            .conversation
            .iter()
            .filter(|(_, entry)| said(&entry.kind).is_some_and(|said| *said == *goal.text))
            .min_by_key(|(_, entry)| far(entry))
            .map(|(id, _)| id);
        // One the agent told otherwise this time: what was found nearest to it.
        let nearest = || {
            let hits = find.hits.iter();
            let far = |hit: &&Hit| self.conversation.get(hit.entry).map(far);
            hits.min_by_key(far).map(Hit::spot)
        };
        // Nothing may be marked in it: it is the message all the same.
        let to = same.map(|id| {
            let hits = &find.hits[find.of(id)];
            hits.first().map_or((id, Part::Text(0), 0), Hit::spot)
        });
        let Some(to) = to.or_else(nearest) else {
            return false;
        };
        find.now = Some(to);
        self.go(tools);
        true
    }
}

impl Model {
    /// The key: the strip of the thread in front. Without one there, the
    /// search of all threads.
    pub(super) fn find_here(&mut self, window: WindowId, focus: Option<Kind>) -> Vec<Effect> {
        let begun = |id: &ThreadId| self.threads.get(id).is_some_and(Thread::begun);
        let Some(id) = focus.and_then(Kind::thread).filter(begun) else {
            return vec![Effect::FocusSearch(window)];
        };
        let from_field = self.field.of(id).focused;
        if let Some(thread) = self.threads.get_mut(&id) {
            let known = thread.conversation.len();
            let find = thread.view.find.get_or_insert_with(|| Find {
                known,
                ..Find::default()
            });
            // Pressed in the strip itself, it was in the box before.
            find.from_field |= from_field;
        }
        vec![Effect::FocusFind(id)]
    }

    /// Opens the strip of the thread with `query`, at the message of `goal`.
    pub(super) fn find_message(&mut self, id: ThreadId, query: String, goal: Goal) {
        let tools = self.settings.tools;
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        let mut find = Find {
            query,
            goal: Some(goal),
            ..Find::default()
        };
        find.read_on(&thread.conversation);
        if let Some(words) = Words::of(&find.query) {
            find.look(&words);
        }
        thread.view.find = Some(find);
        thread.reach_goal(tools);
    }
}

/// The turn that hides the entry while it is folded, by its first entry.
fn folds_in(conversation: &Conversation, id: EntryId) -> Option<EntryId> {
    let turn = conversation.turn_of(id)?;
    let users = conversation.get(id)?.kind.is_users();
    (id < turn.answer && !users).then_some(turn.first)
}

/// Where the words are in the `texts` of the entry.
fn hits(entry: EntryId, texts: &[(Part, String)], words: &Words) -> impl Iterator<Item = Hit> {
    texts.iter().flat_map(move |&(part, ref text)| {
        let all = words.all(text);
        all.map(move |at| Hit { entry, part, at })
    })
}

/// What there is to look through of an entry, as words are compared with it.
fn texts(entry: &Entry) -> Vec<(Part, String)> {
    let parts = parts(&entry.kind).into_iter();
    parts.map(|(part, text)| (part, fold(&text))).collect()
}

/// The same, each text as it is shown.
fn parts(kind: &EntryKind) -> Vec<(Part, Cow<'_, str>)> {
    let markdown = |text: &str, streaming| {
        let stretches = markdown::stretches(text, streaming).into_iter();
        let stretches = stretches.zip(0..);
        stretches
            .map(|(stretch, at)| (Part::Text(at), markdown::plain(&stretch).into()))
            .collect()
    };
    match kind {
        EntryKind::User { text, .. } | EntryKind::Printed(text) => {
            vec![(Part::Text(0), Cow::Borrowed(text.as_str()))]
        }
        EntryKind::Thinking { text, .. } => vec![(Part::Text(0), Cow::Borrowed(text))],
        EntryKind::Assistant { text, streaming } => markdown(text, *streaming),
        EntryKind::MadeRoom(room) => markdown(&room.summary, false),
        EntryKind::Tool(call) => vec![(Part::Target, call.tool.target().to_string().into())],
        EntryKind::Plan(steps) => {
            let steps = steps.iter().zip(0..);
            steps
                .map(|(step, at)| (Part::Step(at), Cow::Borrowed(step.text.as_str())))
                .collect()
        }
        // What waits for an answer is no row yet, and cannot be missed.
        EntryKind::Approval { asked, answer } => match answer {
            Answer::Awaited => Vec::new(),
            _ => vec![(Part::Target, asked.tool.target().to_string().into())],
        },
        EntryKind::Question { asked, answer } => match answer {
            Answer::Awaited => Vec::new(),
            Answer::Given(answer) => vec![
                (Part::Target, in_a_line(answer).to_string().into()),
                (Part::Note, Cow::Borrowed(&asked.text)),
            ],
            Answer::Withdrawn => vec![(Part::Target, Cow::Borrowed(&asked.text))],
        },
        EntryKind::TurnEnd { .. } => Vec::new(),
    }
}

/// An answer of several lines, as its row has it.
pub(crate) fn in_a_line(answer: &str) -> SharedString {
    answer.lines().collect::<Vec<_>>().join(", ").into()
}

/// What a message of the user's or the agent's says, without its marks: as
/// the search of all conversations has it ([`crate::search`]).
fn said(kind: &EntryKind) -> Option<Cow<'_, str>> {
    match kind {
        EntryKind::User { text, .. } => Some(Cow::Borrowed(text)),
        EntryKind::Assistant { text, .. } => Some(markdown::plain_all(text).into()),
        EntryKind::Question {
            asked,
            answer: Answer::Given(answer),
        } => Some(answered(&asked.text, answer).into()),
        _ => None,
    }
}

/// What the user answered and to what, as its row has them.
pub(crate) fn answered(question: &str, answer: &str) -> String {
    format!("{}{BORDER}{question}", in_a_line(answer))
}

// Selects.

/// What the strip of a thread tells.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Told {
    pub(crate) query: String,
    pub(crate) count: usize,
    /// The number of the one the user went to, from 1.
    pub(crate) at: Option<usize>,
}

/// None where there is no strip.
pub(crate) fn told(model: &Model, thread: ThreadId) -> Option<Told> {
    let find = model.threads.get(&thread)?.view.find.as_ref()?;
    Some(Told {
        query: find.query.clone(),
        count: find.hits.len(),
        at: find.at().map(|at| at + 1),
    })
}

/// What is to be marked in this text of the entry.
pub(crate) fn marks(model: &Model, thread: ThreadId, id: EntryId, part: Part) -> Marks {
    let find = model
        .threads
        .get(&thread)
        .and_then(|of| of.view.find.as_ref());
    let Some(find) = find.filter(|find| !find.hits.is_empty()) else {
        return Marks::default();
    };
    let hits = find.hits[find.of(id)].iter().filter(|hit| hit.part == part);
    let mut marks = Marks::default();
    for hit in hits {
        if find.now == Some(hit.spot()) {
            marks.now = Some(marks.ranges.len());
        }
        marks.ranges.push(hit.at.clone());
    }
    marks
}

/// The entry the view of the thread is on its way to, and how many times it
/// was sent by now.
pub(crate) fn sent_to(model: &Model, thread: ThreadId) -> Option<(EntryId, u32)> {
    let find = model.threads.get(&thread)?.view.find.as_ref()?;
    let (entry, ..) = find.now.filter(|_| find.on_its_way)?;
    Some((entry, find.sent))
}
