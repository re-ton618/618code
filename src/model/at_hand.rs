//! The agent of a thread is there by the time a message is sent. One that is only
//! read has none, as that takes a hundred megabytes and more: it is told to be
//! ready with the first letter that is typed, or as a file is added or the
//! microphone opens, which is time enough for it to start.
//!
//! While nothing runs for a thread another program may go on with it, as OMP in
//! a terminal. That is looked for before the agent starts, and no message goes
//! out before what was said is there.
//!
//! Nothing is missed by that. What OMP goes on with by itself after a resume, as
//! the prompts of its `/schedule`, it does in a terminal only, and in no process
//! of this app.

use super::thread::Abreast;
use super::threads::order;
use super::{Effect, Millis, Model, ThreadId};
use crate::agent::Command;

/// How often it is told while more is typed: it goes some minutes after the last
/// time, and may be gone meanwhile.
const AGAIN: Millis = 60_000;

impl Model {
    /// The user begins to say something to the thread.
    pub(super) fn make_ready(&mut self, now: Millis, id: ThreadId) -> Option<Effect> {
        if self.computer.is_some() {
            return None;
        }
        let thread = self.threads.get(&id)?;
        // What is asked on the side goes to the agent of the thread it is about.
        let id = match thread.works_for() {
            Some(about) if thread.is_side_questions() => about,
            Some(_) => return None,
            None => id,
        };
        let thread = self.threads.get(&id)?;
        let told = thread.readied.is_some_and(|at| now - at < AGAIN);
        // Before the first message its agent and its folder may still change.
        if told || thread.session.is_none() || thread.archived || thread.status.in_turn() {
            return None;
        }
        self.readies(now, id)
    }

    pub(super) fn readies(&mut self, now: Millis, id: ThreadId) -> Option<Effect> {
        let setup = self.setup(id)?;
        let thread = self.threads.get_mut(&id)?;
        thread.readied = Some(now);
        thread.begins |= thread.abreast == Abreast::Unsure;
        thread.abreast = Abreast::Asked;
        Some(order(id, Command::Ready(setup)))
    }

    /// Nothing runs for the thread any more, or could be started.
    pub(super) fn rests(&mut self, id: ThreadId) -> Option<Effect> {
        let thread = self.threads.get_mut(&id)?;
        thread.abreast = Abreast::Unsure;
        let of = (thread.desk.project, thread.desk.setup.agent);
        let begun = std::mem::take(&mut thread.begins);
        // It was to tell what can be typed after a slash.
        let ask = begun && self.commands.is_asked(of);
        ask.then_some(Effect::AskCommands(of.0, of.1))
    }
}
