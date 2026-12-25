//! What an agent keeps of the conversation of a thread that nothing runs for,
//! read from its file ([`crate::kept`]) as the thread is first looked at. Before
//! a message goes out it is looked whether another program wrote to that since,
//! as OMP in a terminal.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use serde::Deserialize as _;
use serde_json::{Value, json};

use super::{Agents, Heard, Reached};
use crate::agent::{Agent, Command, Event, Millis, Order, Report, ThreadId, TurnSetup};
use crate::kept::{self, Format, Mark};
use crate::omp;
use crate::omp::process::Frame;
use crate::pi;
use crate::search::Keeper;

/// What was read, as if a process said so: it comes the way that takes.
const READ: &str = "618code_kept";
/// How long a file may take, on a slow disk or a network that does not answer,
/// before the agent is asked instead.
const PATIENCE: Duration = Duration::from_secs(3);

pub(super) fn is_read(said: &Value) -> bool {
    said["type"] == READ
}

/// A file that is being read.
pub(super) struct Reading {
    /// What the agent is asked with where the file does not do.
    pub(super) setup: TurnSetup,
    why: Why,
}

/// What a file is read for.
#[derive(Clone)]
pub(super) enum Why {
    /// All of it is to be told.
    Shown,
    /// Whether it is what it was is to be known, and then the agent is to be there.
    Readied(Option<Mark>),
    /// What it is now that nothing runs for the thread is to be known.
    Rested,
}

impl Reached {
    fn files(&self, agent: Agent) -> (HashMap<String, PathBuf>, &'static Format) {
        let sessions = self.of(agent).sessions();
        match agent {
            Agent::Omp => (
                omp::sessions::within(sessions).files(),
                &omp::sessions::FORMAT,
            ),
            Agent::Pi => (
                pi::sessions::within(sessions).files(),
                &pi::sessions::FORMAT,
            ),
        }
    }
}

/// What a file has that is asked for, as it is told of.
fn look(reached: &Reached, setup: &TurnSetup, session: &str, why: &Why) -> Value {
    let (files, format) = reached.files(setup.agent);
    let folder = &setup.folder;
    let mut said = json!({ "type": READ });
    let kept = match why {
        Why::Shown => kept::read(&files, format, session, folder),
        // A file that is gone has nothing to tell, and what was told stays.
        Why::Readied(mark) => {
            let holds = mark.as_ref().is_some_and(Mark::holds);
            said["same"] = (holds || !files.contains_key(session)).into();
            return said;
        }
        Why::Rested => {
            said["mark"] = json!(kept::mark(&files, format, session));
            return said;
        }
    };
    match kept {
        Ok(kept) => said["data"] = kept,
        Err(why) => {
            let agent = setup.agent.name();
            log::info!("618code: {agent} is asked for a past: {why}");
        }
    }
    said
}

impl Agents {
    /// Reads the file of the thread's session, on a thread of its own.
    pub(super) fn read(&mut self, thread: ThreadId, setup: TurnSetup, why: Why) {
        let Some(session) = setup.session.clone() else {
            return;
        };
        let reading = Reading {
            setup: setup.clone(),
            why: why.clone(),
        };
        self.reading.insert(thread, reading);
        let agent = setup.agent;
        let heard = self.heard.clone();
        let tell = move |said| {
            // Nobody listens any more as the app closes.
            let _ = heard.send(Heard {
                agent,
                thread,
                run: 0,
                frame: Frame::Said(said),
            });
        };
        let nothing = json!({ "type": READ });
        let hangs = self.hangs.entry(agent).or_default().clone();
        // Another would only hang beside it.
        if hangs.load(Ordering::Relaxed) {
            return tell(nothing);
        }
        let (says, said) = channel();
        let (reached, over) = (self.reached.clone(), hangs.clone());
        thread::spawn(move || {
            let _ = says.send(look(&reached, &setup, &session, &why));
            over.store(false, Ordering::Relaxed);
        });
        thread::spawn(move || {
            tell(said.recv_timeout(PATIENCE).unwrap_or_else(|_| {
                hangs.store(true, Ordering::Relaxed);
                // It may be there just now.
                let late = said
                    .try_recv()
                    .inspect(|_| hangs.store(false, Ordering::Relaxed));
                late.unwrap_or(nothing)
            }));
        });
    }

    /// Notes what the file of the thread is, if nothing runs for it any more.
    pub(super) fn may_rest(&mut self, thread: ThreadId) {
        if let Some(setup) = self.threads.get(&thread)
            && !self.runs(thread, setup.agent)
            && !self.reading.contains_key(&thread)
        {
            self.read(thread, setup.clone(), Why::Rested);
        }
    }

    /// A process begins for the thread: what its file is is not to be noted now.
    /// It gives that if it was.
    pub(super) fn begins(&mut self, thread: ThreadId) -> Option<Mark> {
        let rested = |of: &Reading| matches!(of.why, Why::Rested);
        if self.reading.get(&thread).is_some_and(rested) {
            self.reading.remove(&thread);
        }
        self.marks.remove(&thread)
    }

    /// Takes in what was read.
    pub(super) fn take_read(
        &mut self,
        now: Millis,
        thread: ThreadId,
        said: &Value,
        reports: &mut Vec<Report>,
    ) {
        // It may have left meanwhile.
        let Some(Reading { setup, why }) = self.reading.remove(&thread) else {
            return;
        };
        let agent = setup.agent;
        let mut tell = |event| {
            reports.push(Report {
                thread,
                at: now,
                event,
            });
        };
        if matches!(why, Why::Readied(_)) {
            if said["same"] != true {
                return tell(Event::Changed);
            }
            tell(Event::Abreast);
            let command = Command::Ready(setup);
            self.ask(agent, now, Order { thread, command }, reports);
            return self.may_rest(thread);
        }
        let mut mark = &said["mark"];
        if let Some(kept) = said.get("data") {
            mark = &kept["mark"];
            let past = match agent {
                Agent::Omp => self.omp.past(kept, &setup.folder, &mut tell),
                Agent::Pi => self.pi.past(kept, &setup.folder, &mut tell),
            };
            tell(Event::Remembered(Ok(past)));
        } else if matches!(why, Why::Shown) {
            let command = Command::Remember(setup);
            self.ask(agent, now, Order { thread, command }, reports);
        }
        if self.runs(thread, agent) {
            return;
        }
        // What was not told yet is not told by a process that was only asked for
        // something else since, and is still to be found.
        if let Ok(mark) = Mark::deserialize(mark) {
            self.marks.entry(thread).or_insert(mark);
        }
        reports.push(Report {
            thread,
            at: now,
            event: Event::Rests,
        });
    }
}

#[cfg(test)]
mod tests;
