//! Questions beside a thread: OMP's `btw`. The thread's process answers them
//! with what the conversation is by then, whether or not a turn runs, and keeps
//! them apart from it. It answers one at a time.
//!
//! OMP has them by topic, each with the questions that followed it. Here all
//! are one after the other, and one more follows the last topic. A process
//! does not say which that is: what is kept is asked for before its first
//! question.
//!
//! One is only cancelled once OMP began with it: it keeps nothing of one that
//! was cancelled before. What is still told of it then is passed over, and the
//! next one waits for its end.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::process::name_files;
use super::{Link, Omp, spending};
use crate::agent::{Event, Millis, Past, SideOrder, ThreadId, TurnOutcome};

/// The command whose answer has all that was asked, and what the id of a
/// question begins with.
const KEPT: &str = "btw-kept";
const ASK: &str = "btw-ask ";
/// What a notice about one is from.
pub(super) const SOURCE: &str = "btw-history";

#[derive(Default)]
pub(super) struct SideQuestions {
    /// What was asked before is to be told.
    wants_past: bool,
    /// The question that is to be sent.
    waiting: Option<String>,
    /// How far it is known what OMP keeps.
    kept: Kept,
    asked: Option<Asked>,
    /// How many were sent.
    numbered: u32,
}

#[derive(Default)]
enum Kept {
    #[default]
    Unknown,
    /// It is on its way.
    Awaited,
    /// The last topic, where there is one.
    Known(Option<String>),
}

/// The question OMP is at.
struct Asked {
    /// The id of its command.
    id: String,
    /// The topic it is of, once OMP began with it.
    topic: Option<String>,
    /// How much of the answer was told, in bytes.
    told: usize,
    stopped: bool,
}

impl SideQuestions {
    /// The process ends for another one, which has what was not yet sent.
    pub(super) fn goes_on(&mut self, why: &str, tell: &mut impl FnMut(Event)) {
        if self.asked.take().is_some_and(|asked| !asked.stopped) {
            tell(failed(why.to_owned().into()));
        }
        self.kept = Kept::Unknown;
    }

    /// The process is gone, and what was asked of it with it.
    pub(super) fn gone(&mut self, why: &SharedString, tell: &mut impl FnMut(Event)) {
        if std::mem::take(&mut self.wants_past) {
            tell(of_side(Event::Remembered(Err(why.clone()))));
        }
        let asked = self.asked.take().is_some_and(|asked| !asked.stopped);
        if asked || self.waiting.take().is_some() {
            tell(failed(why.clone()));
        }
    }
}

fn of_side(event: Event) -> Event {
    Event::Side(Box::new(event))
}

fn failed(why: SharedString) -> Event {
    of_side(Event::TurnEnded(TurnOutcome::Failed(why)))
}

/// The question of `record` that was asked last, with its answer.
fn last(record: &Value) -> &Value {
    let more = record["followUps"].as_array();
    more.and_then(|more| more.last()).unwrap_or(record)
}

/// How the answer ended; none while it goes on.
fn outcome(turn: &Value) -> Option<TurnOutcome> {
    Some(match turn["status"].as_str() {
        Some("running") => return None,
        Some("complete") => TurnOutcome::Finished,
        Some("error") => {
            let why = turn["error"].as_str().unwrap_or("The model failed.");
            TurnOutcome::Failed(why.to_owned().into())
        }
        _ => TurnOutcome::Stopped,
    })
}

/// All that was asked in `records`, in the order of that.
fn past(records: &Value, epoch: Millis) -> Vec<Past> {
    let time = |turn: &Value, of: &str| turn[of].as_i64().unwrap_or_default() - epoch;
    let records = records.as_array().into_iter().flatten();
    let mut turns: Vec<&Value> = records
        .flat_map(|record| {
            let more = record["followUps"].as_array().into_iter().flatten();
            [record].into_iter().chain(more)
        })
        .collect();
    turns.sort_by_key(|turn| time(turn, "createdAt"));
    let mut past = Vec::new();
    for turn in turns {
        let (at, ended) = (time(turn, "createdAt"), time(turn, "updatedAt"));
        let text = turn["question"].as_str().unwrap_or_default();
        past.push(Past::Prompt {
            at,
            text: text.to_owned().into(),
        });
        let mut event = |event| past.push(Past::Event { at: ended, event });
        let answer = turn["answer"].as_str().unwrap_or_default();
        if !answer.trim().is_empty() {
            event(Event::TextChunk(answer.to_owned()));
            event(Event::TextEnded);
        }
        // One that still runs here is of a process that is gone.
        let outcome = outcome(turn).unwrap_or(TurnOutcome::Stopped);
        event(spending::plainly(Event::TurnEnded(outcome)));
    }
    past
}

impl Omp {
    pub(super) fn side(
        &mut self,
        now: Millis,
        thread: ThreadId,
        order: SideOrder,
        tell: &mut impl FnMut(Event),
    ) {
        match order {
            SideOrder::Remember(setup) => match self.link(now, thread, &setup) {
                Ok(link) => link.remember_side(),
                Err(why) => tell(of_side(Event::Remembered(Err(why.into())))),
            },
            SideOrder::Ask {
                question,
                files,
                setup,
            } => match self.link(now, thread, &setup) {
                Ok(link) => link.ask_on_side(question.to_string(), &files),
                Err(why) => tell(failed(why.into())),
            },
            SideOrder::Stop => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.stop_side();
                }
            }
        }
    }
}

impl Link {
    fn remember_side(&mut self) {
        self.side.wants_past = true;
        self.go_on_side();
    }

    fn ask_on_side(&mut self, mut question: String, files: &[SharedString]) {
        let files: Vec<&str> = files.iter().map(SharedString::as_str).collect();
        name_files(&mut question, &files);
        self.side.waiting = Some(question);
        self.go_on_side();
    }

    fn stop_side(&mut self) {
        self.side.waiting = None;
        if let Some(asked) = &mut self.side.asked {
            asked.stopped = true;
        }
        self.cancel_side();
    }

    /// Cancels the question that is stopped, once OMP began with it.
    fn cancel_side(&self) {
        let asked = self.side.asked.as_ref().filter(|asked| asked.stopped);
        if let Some(topic) = asked.and_then(|asked| asked.topic.as_deref()) {
            self.send(json!({ "type": "btw_cancel", "recordId": topic }));
        }
    }

    /// Whether nothing is asked, or to be.
    pub(super) fn side_rest(&self) -> bool {
        let SideQuestions {
            wants_past,
            waiting,
            kept,
            asked,
            ..
        } = &self.side;
        let awaited = matches!(kept, Kept::Awaited);
        !wants_past && waiting.is_none() && asked.is_none() && !awaited
    }

    /// Does the next thing there is to do, if it can now.
    pub(super) fn go_on_side(&mut self) {
        let hears = self.hears();
        let side = &mut self.side;
        if !hears || side.asked.is_some() || matches!(side.kept, Kept::Awaited) {
            return;
        }
        let topic = match &side.kept {
            Kept::Known(topic) if !side.wants_past => topic.clone(),
            _ if side.wants_past || side.waiting.is_some() => {
                side.kept = Kept::Awaited;
                self.send(json!({ "id": KEPT, "type": "get_btw_history" }));
                return;
            }
            _ => return,
        };
        let Some(question) = side.waiting.take() else {
            return;
        };
        side.numbered += 1;
        let id = format!("{ASK}{}", side.numbered);
        // It is to answer, and not to write a message for the thread.
        let mut ask = json!({ "id": id, "type": "btw", "question": question, "inject": false });
        if let Some(topic) = topic {
            ask["recordId"] = topic.into();
        }
        side.asked = Some(Asked {
            id,
            topic: None,
            told: 0,
            stopped: false,
        });
        self.send(ask);
    }

    /// Takes in what is told of the question OMP is at.
    pub(super) fn side_said(&mut self, now: Millis, said: &Value, tell: &mut impl FnMut(Event)) {
        let side = &mut self.side;
        let Some(asked) = &mut side.asked else {
            return;
        };
        if said["type"] == "btw_delta" {
            let delta = said["delta"].as_str().unwrap_or_default();
            asked.told += delta.len();
            if !asked.stopped && !delta.is_empty() {
                tell(of_side(Event::TextChunk(delta.to_owned())));
            }
            return;
        }
        let record = &said["record"];
        let turn = last(record);
        let topic = record["id"].as_str().map(str::to_owned);
        if asked.topic.is_none() && topic.is_some() {
            asked.topic.clone_from(&topic);
            side.kept = Kept::Known(topic);
            self.cancel_side();
        }
        let Some(outcome) = outcome(turn) else {
            return;
        };
        let Some(asked) = self.side.asked.take() else {
            return;
        };
        if !asked.stopped {
            // Nothing may be missing of it.
            let answer = turn["answer"].as_str().unwrap_or_default();
            if let Some(more) = answer.get(asked.told..).filter(|more| !more.is_empty()) {
                tell(of_side(Event::TextChunk(more.to_owned())));
            }
            tell(of_side(Event::TurnEnded(outcome)));
        }
        self.rests_since = now;
        self.go_on_side();
    }

    /// Takes in the answer to a command; whether it was about them.
    pub(super) fn side_answered(
        &mut self,
        now: Millis,
        said: &Value,
        epoch: Millis,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let id = said["id"].as_str().unwrap_or_default();
        let why = (said["success"] != true).then(|| {
            let why = said["error"].as_str().unwrap_or("OMP refused.");
            SharedString::from(why.to_owned())
        });
        let side = &mut self.side;
        if id == KEPT {
            let records = &said["data"]["records"];
            // The newest comes first.
            let topic = records[0]["id"].as_str().map(str::to_owned);
            side.kept = Kept::Known(topic);
            if std::mem::take(&mut side.wants_past) {
                let past = match why {
                    Some(why) => Err(why),
                    None => Ok(past(records, epoch)),
                };
                tell(of_side(Event::Remembered(past)));
            }
        } else if !id.starts_with(ASK) {
            return false;
        } else if let Some(why) = why
            && let Some(asked) = side.asked.take_if(|asked| asked.id == id)
        {
            // The topic may be gone: the next one begins another.
            side.kept = Kept::Known(None);
            if !asked.stopped {
                tell(failed(why));
            }
        }
        self.rests_since = now;
        self.go_on_side();
        true
    }
}
