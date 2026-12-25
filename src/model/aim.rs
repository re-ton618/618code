//! What is typed for a thread is meant for something from its first letter
//! on: a question that was open then, or the agent, as a message. What is
//! spoken is so from when that began. It is sent there or nowhere: where that
//! cannot be as it is to be sent, nothing goes the first time. The line over
//! the message box tells where it would go now, and only once more sends it
//! there.

use nsh_core::prelude::SharedString;

use super::commands;
use super::select;
use super::thread::Thread;
use super::{Millis, Model, ThreadId};
use crate::agent::RequestId;
use crate::format;

/// How long nobody can have read yet what is new on the screen: an Enter this
/// soon after the line changed was not pressed for that, and what is begun
/// this soon after a question came is not its answer.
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
    at: Aim,
    told: Option<Told>,
}

/// What the user was told that would become of a text, as it was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Told {
    at: Aim,
    when: Millis,
    /// It was told that the agent's command in it would be an answer.
    of_command: bool,
}

/// What becomes of a text that is sent now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    AsMeant(Aim),
    /// As the user was told, at this time.
    AsTold(Aim, Millis),
    /// It is held back.
    Nowhere(Aim),
}

impl Thread {
    /// What a text that is begun now is meant for.
    fn aim(&self, now: Millis) -> Aim {
        match self.aim_before {
            Some((aim, at)) if (0..READ_IN).contains(&(now - at)) => aim,
            _ => self.open_aim(),
        }
    }

    fn open_aim(&self) -> Aim {
        let asks = self.asks();
        asks.map_or(Aim::Message, |asked| Aim::Answer(asked.request))
    }

    /// The agent tells something: another question may be open after it, which
    /// the user has yet to read.
    pub(super) fn may_ask<T>(&mut self, now: Millis, tells: impl FnOnce(&mut Self) -> T) -> T {
        let (aim, was_open) = (self.aim(now), self.open_aim());
        let told = tells(self);
        if self.open_aim() != was_open {
            self.aim_before = Some((aim, now));
        }
        told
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

    fn goes(&self, id: ThreadId) -> Option<Goes> {
        let Aimed { at, told } = self.aimed(id)?;
        let thread = self.threads.get(&id)?;
        let is_command = commands::of_agent(self, id).is_some();
        // Whoever types a command of the agent's hardly means an answer.
        let unclear = |at| is_command && at != Aim::Message;
        if thread.takes(at) && !unclear(at) {
            return Some(Goes::AsMeant(at));
        }
        let told = told.filter(|told| thread.takes(told.at));
        let told = told.filter(|told| told.of_command || !unclear(told.at));
        Some(told.map_or(Goes::Nowhere(at), |told| Goes::AsTold(told.at, told.when)))
    }

    /// What the message that is typed for the thread is sent to.
    pub(super) fn aim(&self, id: ThreadId) -> Aim {
        match self.goes(id) {
            Some(Goes::AsMeant(aim) | Goes::AsTold(aim, _) | Goes::Nowhere(aim)) => aim,
            None => Aim::Message,
        }
    }

    /// What is spoken for the thread from now on is meant for: it goes on
    /// with what is typed.
    pub(super) fn aim_of_words(&self, now: Millis, id: ThreadId) -> Aimed {
        self.aimed(id).unwrap_or_else(|| {
            let thread = self.threads.get(&id);
            Aimed {
                at: thread.map(|of| of.aim(now)).unwrap_or_default(),
                told: None,
            }
        })
    }

    /// The text in the thread's message box is another. It gives what it was,
    /// and whether an arrow brought the new one.
    pub(super) fn type_in(
        &mut self,
        now: Millis,
        id: ThreadId,
        text: String,
    ) -> Option<(String, bool)> {
        let begun = self.aim_of_words(now, id);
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
    /// where it was meant to, or where they were told that it would. If not,
    /// they are told.
    pub(super) fn keeps_aim(&mut self, now: Millis, id: ThreadId) -> bool {
        match self.goes(id) {
            None | Some(Goes::AsMeant(_)) => return true,
            Some(Goes::AsTold(_, when)) => return now - when >= READ_IN,
            Some(Goes::Nowhere(_)) => {}
        }
        let of_command = commands::of_agent(self, id).is_some();
        let (Some(mut aim), Some(thread)) = (self.aimed(id), self.threads.get_mut(&id)) else {
            return true;
        };
        // A command is for the question it was typed for, if that is open.
        let stays = thread.takes(aim.at);
        aim.told = Some(Told {
            at: if stays { aim.at } else { thread.open_aim() },
            when: now,
            of_command,
        });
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
    let goes = model.goes(id)?;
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
    let command = commands::of_agent(model, id);
    let no_command = |asked: &str| {
        let name = command.as_ref()?;
        Some(format!(
            "/{name} would be the answer to {asked}, not a command"
        ))
    };
    let (says, held_back) = match goes {
        Goes::AsMeant(Aim::Message) => return None,
        Goes::AsMeant(Aim::Answer(request)) => {
            (format!("Answers {}", named(Some(request))?), false)
        }
        Goes::AsTold(aim, _) => {
            let says = if let Aim::Answer(request) = aim {
                let asked = named(Some(request))?;
                no_command(&asked).unwrap_or_else(|| format!("Enter now answers {asked}"))
            } else {
                let name = select::called(model, id);
                format!("Enter now sends it to {name} as a message")
            };
            (format!("Not sent yet: {says}"), true)
        }
        Goes::Nowhere(Aim::Message) => (
            format!("Written as a message, not to answer {}", open?),
            false,
        ),
        Goes::Nowhere(Aim::Answer(request)) => {
            let says = match (named(Some(request)), open) {
                (Some(asked), _) => no_command(&asked)?,
                (None, Some(open)) => {
                    format!("Written for a question that is gone, not for {open}")
                }
                (None, None) => "Written for a question that is gone".to_owned(),
            };
            (says, false)
        }
    };
    Some(Line {
        says: says.into(),
        held_back,
    })
}
