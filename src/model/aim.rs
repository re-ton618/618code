//! What is typed for a thread is meant for something from its first letter
//! on: a question that was open then, or the agent, as a message. What is
//! spoken is so from when that began. It is sent there or nowhere: where that
//! is no more so as it is to be sent, nothing goes the first time. The line
//! over the message box tells where it would go now, and only once more sends
//! it there.

use nsh_core::prelude::SharedString;

use super::commands;
use super::select;
use super::thread::Thread;
use super::{Millis, Model, ThreadId};
use crate::agent::RequestId;
use crate::format;

/// How long nobody can have read yet where it goes now: an Enter this soon
/// was not pressed for that.
const READ_IN: Millis = 400;
/// The most letters of a question in the line.
const MOST: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Aim {
    #[default]
    Message,
    Answer(RequestId),
}

/// What a text is meant for. One that nobody typed is a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Aimed {
    pub(super) at: Aim,
    /// When the user was told that this is another than it was.
    told: Option<Millis>,
}

impl Thread {
    /// What a text that is begun now is meant for.
    fn aim(&self) -> Aim {
        let asks = self.asks();
        asks.map_or(Aim::Message, |asked| Aim::Answer(asked.request))
    }

    /// Whether what is meant for that can still go there.
    fn takes(&self, aim: Aim) -> bool {
        match aim {
            Aim::Message => self.asks().is_none(),
            Aim::Answer(request) => self.questions().any(|asked| asked.request == request),
        }
    }
}

impl Model {
    /// What is typed or spoken for the thread, and what that is meant for;
    /// none where nothing is.
    fn aimed(&self, id: ThreadId) -> Option<Aimed> {
        let draft = &self.threads.get(&id)?.desk.draft;
        if draft.text.trim().is_empty() {
            self.voice.capture(id).map(|capture| capture.aim)
        } else {
            Some(draft.aim)
        }
    }

    /// What the message that is typed for the thread is sent to.
    pub(super) fn aim(&self, id: ThreadId) -> Aim {
        self.aimed(id).unwrap_or_default().at
    }

    /// What is spoken for the thread from now on is meant for: it goes on
    /// with what is typed.
    pub(super) fn aim_of_words(&self, id: ThreadId) -> Aimed {
        let begun = || Aimed {
            at: self.threads.get(&id).map(Thread::aim).unwrap_or_default(),
            told: None,
        };
        self.aimed(id).unwrap_or_else(begun)
    }

    /// The text in the thread's message box is another. It gives what it was,
    /// and whether an arrow brought the new one.
    pub(super) fn type_in(&mut self, id: ThreadId, text: String) -> Option<(String, bool)> {
        let begun = self.aim_of_words(id);
        let draft = &mut self.threads.get_mut(&id)?.desk.draft;
        let told = draft.change(text);
        if draft.text.trim().is_empty() {
            draft.aim = Aimed::default();
        } else if told.0.trim().is_empty() {
            draft.aim = begun;
        }
        Some(told)
    }

    /// The user sends what is typed or spoken for the thread: whether it goes
    /// where it was meant to, or where they were told that it goes now. If
    /// not, they are told, and it is meant for that from now on.
    pub(super) fn keeps_aim(&mut self, now: Millis, id: ThreadId) -> bool {
        let Some(aimed) = self.aimed(id) else {
            return true;
        };
        let Some(thread) = self.threads.get_mut(&id) else {
            return true;
        };
        if thread.takes(aimed.at) {
            return aimed.told.is_none_or(|at| now - at >= READ_IN);
        }
        let aim = Aimed {
            at: thread.aim(),
            told: Some(now),
        };
        let draft = &mut thread.desk.draft;
        if !draft.text.trim().is_empty() {
            draft.aim = aim;
        }
        self.voice.aim(id, aim);
        false
    }
}

// Selects.

/// The line over a message box.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub(crate) says: SharedString,
    /// Something was not sent for it.
    pub(crate) held_back: bool,
}

/// The line over the thread's message box, of where what is in it goes: while
/// a question is open, and where that is another than it was meant for.
pub(crate) fn line(model: &Model, id: ThreadId) -> Option<Line> {
    let Aimed { at, told } = model.aimed(id)?;
    let thread = model.threads.get(&id)?;
    let named = |request: Option<RequestId>| {
        let mut questions = thread.questions();
        let asked = match request {
            Some(request) => questions.find(|asked| asked.request == request),
            None => questions.next(),
        };
        asked.map(|asked| format!("\u{201c}{}\u{201d}", format::one_line(&asked.text, MOST)))
    };
    let open = named(None);
    if commands::does(model, id).is_some() {
        return open.map(|_| Line {
            says: "A command, not an answer".into(),
            held_back: false,
        });
    }
    // What tells that has a line of its own.
    if commands::refused(model, id).is_some() {
        return None;
    }
    let says = match (at, told, open) {
        (Aim::Message, None, None) => return None,
        (Aim::Message, Some(_), None) => {
            let name = select::called(model, id);
            format!("Not sent yet: Enter now sends it to {name} as a message")
        }
        (Aim::Message, _, Some(open)) => format!("Written as a message, not to answer {open}"),
        (Aim::Answer(request), _, open) => match (named(Some(request)), open) {
            (Some(asked), _) if told.is_some() => {
                format!("Not sent yet: Enter now answers {asked}")
            }
            (Some(asked), _) => format!("Answers {asked}"),
            (None, Some(open)) => format!("Written for a question that is gone, not for {open}"),
            (None, None) => "Written for a question that is gone".to_owned(),
        },
    };
    Some(Line {
        says: says.into(),
        held_back: told.is_some() && thread.takes(at),
    })
}
