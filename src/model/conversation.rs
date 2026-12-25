//! What was said and done in a thread, entry by entry.

use nsh_core::prelude::SharedString;

use crate::agent::{
    ApprovalRequest, CallId, Decision, FileDiff, MadeRoom, Millis, PlanStep, Question, Spent, Tool,
    TurnOutcome,
};
use crate::markdown::may_show;

/// The place of an entry in its conversation, from the start: entries are
/// only ever added, at the end, so it names one for as long as the thread is
/// not begun anew ([`Model::begin_anew`](super::Model::begin_anew)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct EntryId(pub(crate) u32);

/// Something said or done in a conversation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) at: Millis,
    pub(crate) kind: EntryKind,
}

#[cfg(test)]
impl Entry {
    /// The same without the number of a call, which it has anew each time.
    pub(crate) fn as_told(&self) -> Self {
        let mut told = self.clone();
        if let EntryKind::Tool(of) = &mut told.kind {
            of.call = CallId(0);
        }
        told
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EntryKind {
    User {
        text: SharedString,
        /// Where the files are that went with it.
        files: Vec<SharedString>,
        /// They had Capri pass it on.
        through_capri: bool,
    },
    /// What the agent thought, and how long; none while it does.
    Thinking {
        text: String,
        took: Option<Millis>,
    },
    /// What the agent says, in Markdown.
    Assistant {
        text: String,
        streaming: bool,
    },
    /// What a command the agent carried out itself had to say, as it is.
    Printed(SharedString),
    /// The conversation was summed up for the agent.
    MadeRoom(MadeRoom),
    Tool(ToolCall),
    /// The turn's plan. It changes in place.
    Plan(Vec<PlanStep>),
    Approval {
        asked: ApprovalRequest,
        answer: Answer<Decision>,
    },
    Question {
        asked: Question,
        answer: Answer<SharedString>,
    },
    /// The end of a turn, and what it took.
    TurnEnd {
        outcome: TurnOutcome,
        took: Millis,
        spent: Spent,
    },
}

impl EntryKind {
    /// A message the user wrote.
    pub(super) fn said(text: SharedString, files: Vec<SharedString>) -> Self {
        Self::User {
            text,
            files,
            through_capri: false,
        }
    }

    pub(super) fn is_users(&self) -> bool {
        matches!(self, Self::User { .. })
    }

    /// Whether text still streams into it.
    pub(super) fn grows(&self) -> bool {
        matches!(
            self,
            Self::Thinking { took: None, .. }
                | Self::Assistant {
                    streaming: true,
                    ..
                }
        )
    }

    /// Whether it is what a turn came to, where nothing else follows it.
    fn answers(&self) -> bool {
        matches!(
            self,
            Self::Assistant { .. } | Self::Printed(_) | Self::MadeRoom(_)
        )
    }

    /// Whether the user is still to answer it.
    pub(super) fn awaits_user(&self) -> bool {
        matches!(
            self,
            Self::Approval {
                answer: Answer::Awaited,
                ..
            } | Self::Question {
                answer: Answer::Awaited,
                ..
            }
        )
    }

    /// Nobody answered it, and nobody is to any more.
    pub(super) fn withdraw(&mut self) {
        match self {
            Self::Approval { answer, .. } => *answer = Answer::Withdrawn,
            Self::Question { answer, .. } => *answer = Answer::Withdrawn,
            _ => {}
        }
    }

    /// What it changed in files. An edit that failed or was cut short
    /// changed nothing.
    pub(crate) fn changed(&self) -> &[FileDiff] {
        match self {
            Self::Tool(ToolCall {
                tool,
                state: CallState::Ended {
                    succeeded: true, ..
                },
                ..
            }) => tool.files(),
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolCall {
    pub(crate) call: CallId,
    pub(crate) tool: Tool,
    /// What it printed or read.
    pub(crate) output: String,
    pub(crate) state: CallState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallState {
    Running,
    /// It ended by itself, after this long.
    Ended {
        succeeded: bool,
        took: Millis,
    },
    /// The turn was stopped under it.
    Stopped,
}

/// What came of asking the user.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Answer<T> {
    Awaited,
    Given(T),
    /// The turn was stopped before there was one.
    Withdrawn,
}

/// A turn that ended, by its entries: what was done in it, its answer, its
/// end. The user's message that began it is before it, where there is one:
/// an agent can begin a turn by itself. What the user said while it went on
/// is in it. Nothing is added to it any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Turn {
    pub(crate) first: EntryId,
    /// Where its answer begins, what was said after its last step; where it
    /// ends, if it has none.
    pub(crate) answer: EntryId,
    pub(crate) end: EntryId,
}

/// The entries of a thread, in their order. It remembers which of them were
/// changed ([`crate::model`] tells why).
#[derive(Debug, Default)]
pub(crate) struct Conversation {
    /// How many there are before the first one here. None on the computer; a
    /// phone has only the last of them ([`crate::remote`]), under their numbers.
    before: u32,
    entries: Vec<Entry>,
    /// Those that ended, in their order.
    turns: Vec<Turn>,
    touched: Vec<EntryId>,
    /// The texts that may show pictures and are whole now, or whose turn is over:
    /// for who keeps those ([`super::pictures`]).
    pictured: Vec<EntryId>,
    /// How often anything changed here, and for each entry when it last did: a
    /// phone is told only what is new to it.
    changes: u64,
    changed: Vec<u64>,
}

impl Conversation {
    /// One with nothing in it yet, under whose numbers there was `another`.
    pub(super) fn after(another: &Self) -> Self {
        Self {
            touched: another.iter().map(|(id, _)| id).collect(),
            // What is said in it is new to who knew the other.
            changes: another.changes + 1,
            ..Self::default()
        }
    }

    /// How many there are, with those before the first one here: the number of
    /// the next.
    pub(crate) fn len(&self) -> usize {
        self.before as usize + self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The first one here, or where that would be.
    pub(crate) fn first(&self) -> EntryId {
        EntryId(self.before)
    }

    pub(crate) fn get(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(self.place(id)?)
    }

    /// Where it is among those that are here, or would be.
    fn place(&self, id: EntryId) -> Option<usize> {
        id.0.checked_sub(self.before).map(|at| at as usize)
    }

    fn id(&self, at: usize) -> EntryId {
        EntryId(self.before + at as u32)
    }

    pub(crate) fn last(&self) -> Option<(EntryId, &Entry)> {
        self.iter().next_back()
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = (EntryId, &Entry)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (self.id(at), entry))
    }

    pub(crate) fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// The turn that ended with the entry in it.
    pub(crate) fn turn_of(&self, id: EntryId) -> Option<Turn> {
        let at = self.turns.partition_point(|turn| turn.end < id);
        self.turns.get(at).copied().filter(|turn| turn.first <= id)
    }

    /// The entries from `from` on, before `to`.
    pub(crate) fn between(&self, from: EntryId, to: EntryId) -> &[Entry] {
        let [from, to] = [from, to].map(|id| self.place(id).unwrap_or(0));
        &self.entries[from..to]
    }

    /// How often anything changed here.
    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    /// Those that are new or changed since there were so many changes.
    pub(crate) fn changed_since(&self, changes: u64) -> impl Iterator<Item = (EntryId, &Entry)> {
        let changed = self.iter().zip(&self.changed);
        changed.filter_map(move |(entry, at)| (*at > changes).then_some(entry))
    }

    /// On a phone: there are `length` entries, of which those from `before` on
    /// are to be here, and these are new or others. Whether that is so then: not
    /// if one that is to be here was not told.
    pub(crate) fn take_in(
        &mut self,
        before: EntryId,
        length: u32,
        told: Vec<(EntryId, Entry)>,
    ) -> bool {
        let end = self.len() as u32;
        let old = std::mem::take(&mut self.entries);
        let mut entries: Vec<Option<Entry>> = Vec::new();
        entries.resize_with(length.saturating_sub(before.0) as usize, || None);
        let place = |id: u32| id.checked_sub(before.0).map(|at| at as usize);
        for (id, entry) in (self.before..).zip(old) {
            if let Some(kept) = place(id).and_then(|at| entries.get_mut(at)) {
                *kept = Some(entry);
            }
        }
        for (id, entry) in told {
            if let Some(kept) = place(id.0).and_then(|at| entries.get_mut(at)) {
                *kept = Some(entry);
                self.touched.push(id);
            }
        }
        // Who draws one that is gone is told of it.
        self.touched.extend((length..end).map(EntryId));
        let all = entries.len();
        let here: Vec<Entry> = entries.into_iter().map_while(|entry| entry).collect();
        let whole = here.len() == all;
        self.before = before.0;
        self.turns.clear();
        self.changed.clear();
        for Entry { at, kind } in here {
            self.push(at, kind);
        }
        whole
    }

    /// On a phone: the text of an entry, which was so long, goes on with `more`.
    /// Whether it was that long, or is so by now.
    pub(super) fn grow(&mut self, id: EntryId, length: usize, more: &str) -> bool {
        let Some(at) = self.place(id).filter(|at| *at < self.entries.len()) else {
            return false;
        };
        let text = match &mut self.entries[at].kind {
            EntryKind::Thinking { text, .. } | EntryKind::Assistant { text, .. } => text,
            EntryKind::Tool(call) => &mut call.output,
            _ => return false,
        };
        if text.len() != length {
            return text
                .get(length..)
                .is_some_and(|rest| rest.starts_with(more));
        }
        text.push_str(more);
        self.touch(at);
        true
    }

    /// On a phone: the entry is told once more, with all there is of it.
    pub(super) fn replace(&mut self, id: EntryId, entry: Entry) {
        if let Some(at) = self.place(id).filter(|at| *at < self.entries.len()) {
            self.entries[at] = entry;
            self.touch(at);
        }
    }

    pub(super) fn push(&mut self, at: Millis, kind: EntryKind) {
        if matches!(kind, EntryKind::TurnEnd { .. }) {
            self.end_turn();
            // One that was not there yet may be by now.
            if let Some(turn) = self.turns.last() {
                let from = self.place(turn.first).unwrap_or(0);
                let texts = (from..self.entries.len()).filter(|at| self.is_pictured(*at));
                let texts: Vec<_> = texts.map(|at| self.id(at)).collect();
                self.pictured.extend(texts);
            }
        }
        self.entries.push(Entry { at, kind });
        self.changes += 1;
        self.changed.push(self.changes);
    }

    /// The system's clock was set `by` this much later ([`super::clock`]).
    pub(super) fn clock_set(&mut self, by: Millis) {
        for at in 0..self.entries.len() {
            let entry = &mut self.entries[at];
            let moved = super::clock::moved(entry.at, by);
            if moved != entry.at {
                entry.at = moved;
                self.touch(at);
            }
        }
    }

    /// The entries since the last turn's end are a turn: its end comes next.
    fn end_turn(&mut self) {
        let last = self.turns.last().and_then(|turn| self.place(turn.end));
        let from = last.map_or(0, |end| end + 1);
        let entries = &self.entries[from..];
        let begun = entries.first().is_some_and(|entry| entry.kind.is_users());
        let first = from + usize::from(begun);
        let says = |entry: &&Entry| entry.kind.answers();
        let said = self.entries[first..].iter().rev().take_while(says).count();
        let end = self.entries.len();
        let turn = Turn {
            first: self.id(first),
            answer: self.id(end - said),
            end: self.id(end),
        };
        self.turns.push(turn);
    }

    /// The last entry goes, where it is a message of the user's that nothing
    /// came after.
    pub(super) fn take_back_message(&mut self) {
        self.take_back(EntryKind::is_users);
    }

    /// The same where it is something asked that waits for an answer.
    pub(super) fn take_back_question(&mut self) {
        self.take_back(EntryKind::awaits_user);
    }

    fn take_back(&mut self, is: impl Fn(&EntryKind) -> bool) {
        if self.entries.pop_if(|entry| is(&entry.kind)).is_some() {
            self.changed.pop();
            self.changes += 1;
        }
        let left = self.len() as u32;
        self.touched.retain(|id| id.0 < left);
    }

    /// The last entry `finds` takes, to be changed.
    pub(super) fn edit(&mut self, finds: impl Fn(&EntryKind) -> bool) -> Option<&mut Entry> {
        let at = self.entries.iter().rposition(|entry| finds(&entry.kind))?;
        self.touch(at);
        Some(&mut self.entries[at])
    }

    /// The last entry, if `takes` does, to be changed.
    pub(super) fn edit_last(&mut self, takes: impl Fn(&EntryKind) -> bool) -> Option<&mut Entry> {
        let at = self.entries.len().checked_sub(1)?;
        if !takes(&self.entries[at].kind) {
            return None;
        }
        self.touch(at);
        Some(&mut self.entries[at])
    }

    /// An entry of this turn that waits for something, to be changed.
    pub(super) fn edit_open(&mut self) -> Option<&mut Entry> {
        let before = |entry: &Entry| matches!(entry.kind, EntryKind::TurnEnd { .. });
        let from = self.entries.iter().rposition(before);
        let from = from.map_or(0, |end| end + 1);
        let open = |entry: &Entry| match &entry.kind {
            EntryKind::Tool(call) => call.state == CallState::Running,
            kind => kind.awaits_user(),
        };
        let at = from + self.entries[from..].iter().position(open)?;
        self.touch(at);
        Some(&mut self.entries[at])
    }

    /// The last entry is whole, which was still written.
    pub(super) fn is_written(&mut self) {
        let last = self.entries.len().checked_sub(1);
        if let Some(at) = last.filter(|at| self.is_pictured(*at)) {
            self.pictured.push(self.id(at));
        }
    }

    fn is_pictured(&self, at: usize) -> bool {
        matches!(&self.entries[at].kind, EntryKind::Assistant { text, .. } if may_show(text))
    }

    pub(super) fn take_pictured(&mut self) -> impl Iterator<Item = EntryId> {
        self.pictured.drain(..)
    }

    fn touch(&mut self, at: usize) {
        self.changes += 1;
        self.changed[at] = self.changes;
        let id = self.id(at);
        if self.touched.last() != Some(&id) {
            self.touched.push(id);
        }
    }

    /// Those that were changed since they were last taken.
    pub(super) fn touched(&self) -> &[EntryId] {
        &self.touched
    }

    pub(super) fn take_touched(&mut self) -> impl Iterator<Item = EntryId> {
        self.touched.drain(..)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> EntryKind {
        EntryKind::said(text.to_owned().into(), Vec::new())
    }

    fn answered(text: &str) -> EntryKind {
        EntryKind::Assistant {
            text: text.to_owned(),
            streaming: false,
        }
    }

    fn end() -> EntryKind {
        EntryKind::TurnEnd {
            outcome: TurnOutcome::Finished,
            took: 0,
            spent: Spent::default(),
        }
    }

    /// Three turns of a question, an answer and an end each.
    fn three_turns() -> Conversation {
        let mut whole = Conversation::default();
        for text in ["one", "two", "three"] {
            for kind in [said(text), answered(text), end()] {
                whole.push(0, kind);
            }
        }
        whole
    }

    /// What `phone` is told, which had all until there were `known` changes.
    fn tell(phone: &mut Conversation, whole: &Conversation, from: u32, known: u64) -> bool {
        let told = whole.changed_since(known);
        let told = told.map(|(id, entry)| (id, entry.clone())).collect();
        phone.take_in(EntryId(from), whole.len() as u32, told)
    }

    fn same(phone: &Conversation, whole: &Conversation) {
        assert_eq!(phone.len(), whole.len());
        for (id, entry) in phone.iter() {
            assert_eq!(whole.get(id), Some(entry));
        }
        let from = phone.first();
        let turns = whole.turns().iter().filter(|turn| turn.end >= from);
        assert_eq!(phone.turns(), turns.copied().collect::<Vec<_>>());
    }

    #[test]
    fn a_phone_has_the_last_entries_under_their_numbers_and_the_same_turns() {
        let mut whole = three_turns();
        let mut phone = Conversation::default();
        assert!(tell(&mut phone, &whole, 3, 0));
        same(&phone, &whole);
        assert_eq!((phone.first(), phone.get(EntryId(2))), (EntryId(3), None));

        // More comes, and one changes.
        let known = whole.changes();
        whole.push(1, said("four"));
        whole.push(1, answered("f"));
        assert!(tell(&mut phone, &whole, 3, known));
        let known = whole.changes();
        let last = whole.edit_last(|kind| kind.answers()).unwrap();
        last.kind = answered("four");
        assert_eq!(whole.changed_since(known).count(), 1);
        phone.touched.clear();
        assert!(tell(&mut phone, &whole, 3, known));
        assert_eq!(phone.touched(), [EntryId(10)]);
        same(&phone, &whole);

        // The earlier ones are asked for.
        let earlier = whole.iter().take(3).map(|(id, of)| (id, of.clone()));
        assert!(phone.take_in(EntryId(0), 11, earlier.collect()));
        same(&phone, &whole);
        // It lets go of them again.
        assert!(phone.take_in(EntryId(6), 11, Vec::new()));
        same(&phone, &whole);
    }

    #[test]
    fn what_was_taken_back_or_begun_anew_is_told_as_what_came_in_its_place() {
        let mut whole = three_turns();
        whole.push(1, said("never taken"));
        let mut phone = Conversation::default();
        assert!(tell(&mut phone, &whole, 0, 0));
        let known = whole.changes();
        whole.take_back_message();
        whole.push(2, said("in its place"));
        assert!(tell(&mut phone, &whole, 0, known));
        same(&phone, &whole);

        let known = whole.changes();
        let mut anew = Conversation::after(&whole);
        anew.push(3, said("another"));
        phone.touched.clear();
        assert!(tell(&mut phone, &anew, 0, known));
        same(&phone, &anew);
        // Each that is gone is told of to who drew it.
        assert_eq!(phone.touched().len(), 10);
    }

    #[test]
    fn a_phone_that_missed_an_entry_knows_it() {
        let whole = three_turns();
        let mut phone = Conversation::default();
        let last = whole.iter().skip(8).map(|(id, of)| (id, of.clone()));
        assert!(!phone.take_in(EntryId(6), 9, last.collect()));
    }
}
