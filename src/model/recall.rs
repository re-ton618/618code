//! Up and Down in a message box that is empty: they bring back what was sent
//! in the thread before, from the last on, and what waits to be sent. They go
//! on for as long as that is not changed. Then it is a draft like any other,
//! and the arrows are the field's.

use std::borrow::Cow;

use super::conversation::EntryKind;
use super::field::{Written, units};
use super::pasted::clean;
use super::thread::{Draft, Thread};
use super::{Effect, Model, ThreadId};

/// What an arrow brought to the message box. It may be on its way there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Recalled {
    /// Which of the messages it is, from the first on; past the last for
    /// the empty box after them.
    at: usize,
    text: String,
}

impl Draft {
    /// The text is another; it gives what it was, and whether an arrow
    /// brought the new one.
    pub(super) fn change(&mut self, text: String) -> (String, bool) {
        self.recalled.take_if(|recalled| recalled.text != text);
        let was = std::mem::replace(&mut self.text, text);
        (was, self.recalled.is_some())
    }
}

impl Thread {
    /// How many messages there are to recall.
    pub(super) fn said(&self) -> usize {
        messages(self).count()
    }

    /// The past was read, before the messages that were `known`: what an
    /// arrow brought is as much further on.
    pub(super) fn recall_from(&mut self, known: usize) {
        let more = self.said() - known;
        if let Some(recalled) = &mut self.desk.draft.recalled {
            recalled.at += more;
        }
    }
}

impl Model {
    /// An arrow was pressed: up for less than 0.
    pub(super) fn recall(&mut self, id: ThreadId, by: isize) -> Vec<Effect> {
        let Some(thread) = self.threads.get(&id) else {
            return Vec::new();
        };
        let draft = &thread.desk.draft;
        let messages: Vec<String> = messages(thread).map(|text| clean(&text)).collect();
        let from = match &draft.recalled {
            // The one before is still to come.
            Some(recalled) if recalled.text != draft.text => return Vec::new(),
            Some(recalled) if !draft.text.is_empty() => recalled.at,
            None if !draft.text.is_empty() => return Vec::new(),
            _ => messages.len(),
        };
        // The same twice is told once.
        let differs = |at: &usize| messages[*at] != draft.text;
        let to = if by < 0 {
            let found = (0..from.min(messages.len())).rev().find(differs);
            found.map(|at| (at, messages[at].clone()))
        } else if draft.text.is_empty() {
            None
        } else {
            let found = (from + 1..messages.len()).find(differs);
            Some(found.map_or_else(
                || (messages.len(), String::new()),
                |at| (at, messages[at].clone()),
            ))
        };
        let Some((at, text)) = to else {
            return Vec::new();
        };
        let written = Written {
            over: Some(0..units(&draft.text)),
            text: text.clone(),
            caret: None,
            takes_keyboard: false,
        };
        if let Some(desk) = self.desk_mut(id) {
            desk.draft.recalled = Some(Recalled { at, text });
        }
        vec![Effect::Write(id, written)]
    }
}

/// What the user said in the thread, in its order, which stays as one that
/// waits goes out.
fn messages(thread: &Thread) -> impl Iterator<Item = Cow<'_, str>> {
    let said = thread.conversation.iter();
    let said = said.filter_map(|(_, entry)| match &entry.kind {
        EntryKind::User { text, .. } => Some(Cow::Borrowed(text.as_str())),
        _ => None,
    });
    let steered = thread.steered.iter().map(|of| &of.message);
    let mut waiting: Vec<_> = steered.chain(&thread.queue).collect();
    waiting.sort_by_key(|message| message.id);
    let waiting = waiting.into_iter().map(|message| message.draft.whole());
    said.chain(waiting).filter(|text| !text.trim().is_empty())
}

// Selects.

/// Whether the arrows bring back messages in the thread's field now.
pub(crate) fn takes_arrows(model: &Model, thread: ThreadId) -> bool {
    let field = model.field.of(thread);
    field.focused
        && !field.composing
        && model.threads.get(&thread).is_some_and(|thread| {
            let draft = &thread.desk.draft;
            draft.recalled.is_some() || (draft.text.is_empty() && messages(thread).next().is_some())
        })
}

#[cfg(test)]
mod tests;
