//! The picture of an answer that is open large over a window, and what tells
//! the pictures of one answer from those of any other. What pictures there are
//! the store looks up ([`crate::store`]).

use nsh_core::prelude::SharedString;

use super::conversation::{Entry, EntryKind};
use super::{EntryId, Model, Outcome, Reach, ThreadId, WindowId};

#[derive(Debug, Default)]
pub(crate) struct State {
    large: Option<(WindowId, Large)>,
}

/// A picture as it is open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Large {
    pub(crate) file: SharedString,
    /// The one the agent named: that is drawn from a copy.
    pub(crate) named: SharedString,
    /// In pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// What it shows, as the agent says.
    pub(crate) says: SharedString,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// One was pressed in this window.
    Opened(WindowId, Large),
    Closed,
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    model.pictures.large = match message {
        Message::Opened(window, large) => Some((window, large)),
        Message::Closed => None,
    };
    Reach::Model.into()
}

impl State {
    /// The window closes.
    pub(super) fn leave(&mut self, window: WindowId) {
        self.large.take_if(|(of, _)| *of == window);
    }

    /// All of them do.
    pub(super) fn leave_all(&mut self) {
        self.large = None;
    }
}

/// The one that is open over the window.
pub(crate) fn large(model: &Model, window: WindowId) -> Option<Large> {
    let (of, large) = model.pictures.large.as_ref()?;
    (*of == window).then(|| large.clone())
}

/// Which text it is that shows pictures.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shows {
    /// The conversation it is in: the same after a restart.
    pub(crate) session: Option<SharedString>,
    /// How many of its kind are before it. The number of its entry is another
    /// after a restart where something was done that the agent keeps nothing of,
    /// as `/context`.
    pub(crate) nth: usize,
    pub(crate) sums_up: bool,
    /// More of it still comes.
    pub(crate) grows: bool,
}

pub(crate) fn shows(model: &Model, thread: ThreadId, entry: EntryId) -> Option<Shows> {
    let thread = model.threads.get(&thread)?;
    let kind = |of: &Entry| match of.kind {
        EntryKind::Assistant { .. } => Some(false),
        EntryKind::MadeRoom(_) => Some(true),
        _ => None,
    };
    let of = thread.conversation.get(entry)?;
    let sums_up = kind(of)?;
    let before = thread.conversation.iter().take_while(|(id, _)| *id < entry);
    Some(Shows {
        session: thread.session.clone(),
        nth: before.filter(|(_, of)| kind(of) == Some(sums_up)).count(),
        sums_up,
        grows: of.kind.grows(),
    })
}

/// What the text says, in Markdown.
pub(crate) fn text(model: &Model, thread: ThreadId, entry: EntryId) -> Option<&str> {
    match &model.threads.get(&thread)?.conversation.get(entry)?.kind {
        EntryKind::Assistant { text, .. } => Some(text),
        EntryKind::MadeRoom(room) => Some(&room.summary),
        _ => None,
    }
}

impl Model {
    /// The texts with pictures that are whole since this was last asked, and
    /// those of the turns that ended since.
    pub(crate) fn take_pictured(&mut self) -> Vec<(ThreadId, EntryId)> {
        let mut pictured = Vec::new();
        for (&id, thread) in &mut self.threads {
            let of = thread.conversation.take_pictured();
            pictured.extend(of.map(|entry| (id, entry)));
        }
        pictured
    }
}
