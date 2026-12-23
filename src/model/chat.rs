//! How the chat is looked at: what is unfolded, how far it is scrolled, and
//! whether the microphone listens.

use std::collections::HashSet;

use nsh_core::prelude::SharedString;

use super::conversation::{Entry, EntryId, EntryKind};
use super::settings::ToolDensity;
use super::thread::{Draft, Status};
use super::{Millis, Model, Outcome, Reach, ThreadId};

/// How a thread's tab is looked at. It is the thread's, so it outlives the
/// tab and goes with it to another window.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct View {
    /// The entries that are the other way round than they are at first
    /// ([`unfolded_at_first`]).
    flipped: HashSet<EntryId>,
    pub(crate) scroll: Scroll,
}

/// Where a conversation is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum Scroll {
    /// At its end, which it follows.
    #[default]
    End,
    /// The user scrolled up: the entry at the top of the view, and how far
    /// the view begins past the entry's own top, in points.
    At { entry: EntryId, offset: f32 },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct State {
    /// The thread whose composer the microphone listens for, and since when.
    pub(crate) listening: Option<(ThreadId, Millis)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The entry was pressed: it unfolds, or folds.
    Flipped(ThreadId, EntryId),
    Scrolled(ThreadId, Scroll),
    /// The microphone of the thread's composer was pressed: it listens, or
    /// no longer does.
    MicrophonePressed(ThreadId),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Flipped(id, entry) => {
            if let Some(thread) = model.threads.get_mut(&id)
                && !thread.view.flipped.remove(&entry)
            {
                thread.view.flipped.insert(entry);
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
        Message::MicrophonePressed(id) => {
            model.chat.listening = match model.chat.listening {
                Some((of, _)) if of == id => None,
                _ => Some((id, now)),
            };
            Reach::Model.into()
        }
    }
}

/// Whether an entry is unfolded before anyone pressed it: thoughts and what
/// a turn changed are not, tool calls as Settings has them.
fn unfolded_at_first(entry: &Entry, tools: ToolDensity) -> bool {
    match &entry.kind {
        EntryKind::Tool(_) => tools == ToolDensity::Unfolded,
        EntryKind::Thinking { .. } | EntryKind::TurnEnd { .. } => false,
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

/// A file a turn changed, over all of its edits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChangedFile {
    pub(crate) path: SharedString,
    pub(crate) added: u32,
    pub(crate) removed: u32,
}

/// What the turn that ends with `end` changed, the file it came to first
/// first.
pub(crate) fn changed_in_turn(model: &Model, thread: ThreadId, end: EntryId) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    let Some(thread) = model.threads.get(&thread) else {
        return files;
    };
    let turn = (0..end.0)
        .rev()
        .map_while(|at| thread.conversation.get(EntryId(at)))
        .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. }));
    for diff in turn.filter_map(|entry| entry.kind.changed()) {
        // From the end of the turn on: an earlier edit of a file moves it
        // to where it was come to first.
        let (mut added, mut removed) = (diff.added, diff.removed);
        if let Some(at) = files.iter().position(|file| file.path == diff.path) {
            let known = files.remove(at);
            added += known.added;
            removed += known.removed;
        }
        files.push(ChangedFile {
            path: diff.path.clone(),
            added,
            removed,
        });
    }
    files.reverse();
    files
}

/// What the user said to begin the turn that failed at `end`, to be said
/// again; none once something came after it.
pub(crate) fn retry(model: &Model, thread: ThreadId, end: EntryId) -> Option<Draft> {
    let thread = model.threads.get(&thread)?;
    let (last, _) = thread.conversation.last()?;
    if last != end || thread.status != Status::Failed {
        return None;
    }
    thread
        .conversation
        .iter()
        .rev()
        .find_map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, attachments } => Some(Draft {
                text: text.to_string(),
                attachments: attachments.clone(),
            }),
            _ => None,
        })
}

/// Since when the microphone listens for the thread's composer.
pub(crate) fn listening(model: &Model, id: ThreadId) -> Option<Millis> {
    model
        .chat
        .listening
        .filter(|(of, _)| *of == id)
        .map(|(_, since)| since)
}
