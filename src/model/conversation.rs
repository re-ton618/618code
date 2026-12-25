//! What was said and done in a thread, entry by entry.

use nsh_core::prelude::SharedString;

use crate::agent::{
    ApprovalRequest, CallId, Decision, FileDiff, MadeRoom, Millis, PlanStep, Question, Spent, Tool,
    TurnOutcome,
};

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
    entries: Vec<Entry>,
    /// Those that ended, in their order.
    turns: Vec<Turn>,
    touched: Vec<EntryId>,
}

impl Conversation {
    /// One with nothing in it yet, under whose numbers there was `another`.
    pub(super) fn after(another: &Self) -> Self {
        Self {
            touched: another.iter().map(|(id, _)| id).collect(),
            ..Self::default()
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn get(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(id.0 as usize)
    }

    pub(crate) fn last(&self) -> Option<(EntryId, &Entry)> {
        self.iter().next_back()
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = (EntryId, &Entry)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (EntryId(at as u32), entry))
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
        &self.entries[from.0 as usize..to.0 as usize]
    }

    pub(super) fn push(&mut self, at: Millis, kind: EntryKind) {
        if matches!(kind, EntryKind::TurnEnd { .. }) {
            self.end_turn();
        }
        self.entries.push(Entry { at, kind });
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
        let from = self.turns.last().map_or(0, |turn| turn.end.0 as usize + 1);
        let entries = &self.entries[from..];
        let begun = entries.first().is_some_and(|entry| entry.kind.is_users());
        let first = from + usize::from(begun);
        let says = |entry: &&Entry| entry.kind.answers();
        let said = self.entries[first..].iter().rev().take_while(says).count();
        let end = self.entries.len();
        let turn = Turn {
            first: EntryId(first as u32),
            answer: EntryId((end - said) as u32),
            end: EntryId(end as u32),
        };
        self.turns.push(turn);
    }

    /// The last entry goes, where it is a message of the user's that nothing
    /// came after.
    pub(super) fn take_back_message(&mut self) {
        self.entries.pop_if(|entry| entry.kind.is_users());
        let left = self.entries.len() as u32;
        self.touched.retain(|id| id.0 < left);
    }

    /// The same where it is something asked that waits for an answer.
    pub(super) fn take_back_question(&mut self) {
        self.entries.pop_if(|entry| entry.kind.awaits_user());
        let left = self.entries.len() as u32;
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

    fn touch(&mut self, at: usize) {
        let id = EntryId(at as u32);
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
