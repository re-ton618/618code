//! How the chat is looked at: what is unfolded, and how far it is scrolled.
//! Which of its entries are rows is in [`super::turns`].

use std::collections::HashSet;

use super::conversation::{Conversation, Entry, EntryId, EntryKind};
use super::find::Find;
use super::settings::ToolDensity;
use super::thread::Draft;
use super::turns::Row;
use super::{Model, Outcome, Reach, ThreadId};

/// How a thread's tab is looked at. It is the thread's, so it outlives the
/// tab and goes with it to another window.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct View {
    /// The entries that are the other way round than they are at first
    /// ([`unfolded_at_first`]).
    flipped: HashSet<EntryId>,
    /// The task of one that works for another is shown whole.
    pub(crate) task_unfolded: bool,
    /// The turns that ended and show their work, by their first entries.
    pub(super) unfolded_turns: HashSet<EntryId>,
    pub(crate) scroll: Scroll,
    /// The strip that finds words in it, while it is open.
    pub(super) find: Option<Find>,
}

impl View {
    /// The last turn ended, and folds: but not away from under a user who
    /// scrolled up to read in it. That is so from the entry over its first
    /// on, which is what the user began it with or the end of the one before.
    pub(super) fn turn_ended(&mut self, conversation: &Conversation) {
        if let Scroll::At {
            row: Row::Entry(top),
            ..
        } = self.scroll
            && let Some(turn) = conversation.turns().last()
            && (turn.first.0.saturating_sub(1)..turn.answer.0).contains(&top.0)
        {
            self.unfolded_turns.insert(turn.first);
        }
    }

    /// Whether the user pressed it, and not again since.
    pub(super) fn is_flipped(&self, id: EntryId) -> bool {
        self.flipped.contains(&id)
    }

    /// Unfolds an entry, or folds it; whether it was the other way round.
    pub(super) fn unfold(
        &mut self,
        id: EntryId,
        entry: &Entry,
        unfolded: bool,
        tools: ToolDensity,
    ) -> bool {
        let is = unfolded_at_first(entry, tools) != self.flipped.contains(&id);
        if is != unfolded {
            flip(&mut self.flipped, id);
        }
        is != unfolded
    }
}

/// Where a conversation is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum Scroll {
    /// At its end, which it follows.
    #[default]
    End,
    /// The user scrolled up: the row at the top of the view, and how far
    /// the view begins past the row's own top, in points.
    At { row: Row, offset: f32 },
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The entry was pressed: it unfolds, or folds.
    Flipped(ThreadId, EntryId),
    /// The task over the conversation was: it does the same.
    TaskFlipped(ThreadId),
    /// The work of the turn that begins with this entry was: so does that.
    TurnFlipped(ThreadId, EntryId),
    Scrolled(ThreadId, Scroll),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Flipped(id, entry) => {
            if let Some(thread) = model.threads.get_mut(&id) {
                flip(&mut thread.view.flipped, entry);
            }
            model.unfolded_by_hand(id, entry);
            Reach::Model.into()
        }
        Message::TurnFlipped(id, first) => {
            if let Some(thread) = model.threads.get_mut(&id) {
                flip(&mut thread.view.unfolded_turns, first);
            }
            Reach::Model.into()
        }
        Message::TaskFlipped(id) => {
            if let Some(thread) = model.threads.get_mut(&id) {
                thread.view.task_unfolded = !thread.view.task_unfolded;
            }
            Reach::Model.into()
        }
        Message::Scrolled(id, scroll) => {
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            let followed = thread.view.scroll == Scroll::End;
            thread.view.scroll = scroll;
            // Where it is matters to a view that is made later; only that
            // it left the end, or is back, shows in the one there is.
            if followed == (scroll == Scroll::End) {
                Reach::Nothing.into()
            } else {
                Reach::Model.into()
            }
        }
    }
}

fn flip(entries: &mut HashSet<EntryId>, entry: EntryId) {
    if !entries.remove(&entry) {
        entries.insert(entry);
    }
}

/// Whether an entry is unfolded before anyone pressed it: thoughts,
/// summaries, long messages and what a turn changed are not, tool calls as
/// Settings has them.
fn unfolded_at_first(entry: &Entry, tools: ToolDensity) -> bool {
    match &entry.kind {
        EntryKind::Tool(_) => tools == ToolDensity::Unfolded,
        EntryKind::User { .. }
        | EntryKind::Thinking { .. }
        | EntryKind::MadeRoom(_)
        | EntryKind::TurnEnd { .. } => false,
        _ => true,
    }
}

// Selects.

pub(crate) fn unfolded(model: &Model, thread: ThreadId, id: EntryId) -> bool {
    model.threads.get(&thread).is_some_and(|thread| {
        thread.conversation.get(id).is_some_and(|entry| {
            unfolded_at_first(entry, model.settings.tools) != thread.view.flipped.contains(&id)
        })
    })
}

/// Whether the conversation follows its end; else it offers the way there.
pub(crate) fn follows_end(model: &Model, thread: ThreadId) -> bool {
    model
        .threads
        .get(&thread)
        .is_none_or(|thread| thread.view.scroll == Scroll::End)
}

/// What the user said to begin the turn that failed at `end`, to be said
/// again; none once something came after it, nor where another agent began
/// it.
pub(crate) fn retry(model: &Model, thread: ThreadId, end: EntryId) -> Option<Draft> {
    let thread = model.threads.get(&thread)?;
    let (last, _) = thread.conversation.last()?;
    if last != end
        || !thread.status.failed()
        || (thread.parent.is_some() && !thread.is_side_questions())
    {
        return None;
    }
    thread.last_message()
}
