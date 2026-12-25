//! The agents that a thread's agent hands work to, with OMP's `task` tool.
//! They run in the process of the thread, which tells of them and passes on
//! what they are told.
//!
//! # What is asked for
//!
//! At its level `progress` OMP tells when one begins, what its task is and
//! when it ends, in a few KB a second. At `events` it tells all they say and
//! do, and with each word of a message the whole of it so far, twice: one
//! that worked for twelve seconds came to 2.6 MB. So `events` is asked for
//! only while one that works is followed; it is for all of a process then,
//! and what the others say is passed over here.
//!
//! What one did before it was followed is asked for as it is, and what it
//! does until that is there is held back. As it ends it is asked for once
//! more, and kept: a later process of the thread knows nothing of it, and
//! this one is given up at rest.
//!
//! They ask the user for nothing: that they may work at all is what the
//! `task` call was allowed for.

use std::collections::{BTreeMap, HashMap};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::calls::{Called, called};
use super::process::{Line, Pipe};
use super::{Numbers, history, spent};
use crate::agent::{Event, Millis, News, Past, SubagentOrder, Task, TurnOutcome};
use crate::model::subagents::TAKEN_IN;

/// What the ids of the commands begin with whose answers matter, before the
/// name of the one that is asked for its past, and the number of a message.
const PAST: &str = "subagent-past ";
const TELL: &str = "subagent-tell ";
/// Why the past of one is not there.
const GONE: &str = "Its process ended, and nothing was kept of it.";

/// Those of a thread.
#[derive(Default)]
pub(super) struct Subagents {
    by_name: BTreeMap<String, Subagent>,
    /// Where the thread works, and so do they.
    folder: SharedString,
    /// The process tells all that they say and do.
    events: bool,
    /// When the last of them ended.
    ended_at: Option<Millis>,
    /// The messages on their way, by the ids of their commands, and to whom.
    telling: BTreeMap<String, (String, SharedString)>,
}

#[derive(Default)]
struct Subagent {
    task: Task,
    /// How it ended; none while it works.
    ended: Option<TurnOutcome>,
    followed: Followed,
    /// How many answers are to come that have its past.
    asked: u32,
    /// Its past, once it ended, or why nobody has it any more.
    kept: Option<Result<Vec<Past>, SharedString>>,
    /// When its last tool ended, by OMP's clock.
    used: Option<i64>,
}

#[derive(Default)]
enum Followed {
    #[default]
    No,
    /// Its past is on its way. What it said since that was asked for: OMP
    /// may have read the past before that, or after.
    Awaited(Vec<Value>),
    /// Its past was told, and what it does is as it does it.
    Live(Live),
}

/// How far one that is followed was told of.
#[derive(Default)]
struct Live {
    /// The calls nothing came of so far.
    calls: HashMap<String, Called>,
    /// The block of the message it writes that was told last, and how much
    /// of that, in bytes.
    block: usize,
    told: usize,
    /// Why its last message failed.
    complaint: Option<String>,
}

/// When something is said, and what it takes to pass it on.
pub(super) struct Moment<'a> {
    pub(super) now: Millis,
    /// When the app started, in milliseconds of the system's clock.
    pub(super) epoch: Millis,
    pub(super) numbers: &'a mut Numbers,
    /// The way to the thread's process, while it has one.
    pub(super) pipe: Option<&'a dyn Pipe>,
}

impl Moment<'_> {
    fn send(&self, line: Value) {
        if let Some(pipe) = self.pipe {
            pipe.send(Line::Json(line));
        }
    }
}

fn did(name: &str, event: Event) -> Event {
    news(name, News::Did(Box::new(event)))
}

fn news(name: &str, news: News) -> Event {
    Event::Subagent {
        name: name.to_owned().into(),
        news,
    }
}

impl Subagents {
    /// A process of the thread starts, in `folder`, at the level `progress`.
    pub(super) fn start(&mut self, folder: &SharedString) {
        self.folder = folder.clone();
        self.events = false;
    }

    /// Whether one of them works.
    pub(super) fn work(&self) -> bool {
        self.by_name.values().any(|of| of.ended.is_none())
    }

    /// Whether none of them works, and the thread's agent took in what came of
    /// them.
    pub(super) fn are_done(&self, now: Millis) -> bool {
        !self.work() && self.ended_at.is_none_or(|at| now - at >= TAKEN_IN)
    }

    pub(super) fn order(
        &mut self,
        name: &str,
        order: SubagentOrder,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) {
        let Some(of) = self.by_name.get_mut(name) else {
            return;
        };
        match order {
            SubagentOrder::Follow => {
                of.followed = Followed::Awaited(Vec::new());
                return self.follow(name, moment, tell);
            }
            SubagentOrder::Leave => {
                of.followed = Followed::No;
            }
            SubagentOrder::Tell(text) => {
                let id = format!("{TELL}{}", moment.numbers.next());
                moment.send(json!({
                    "id": id, "type": "steer_subagent",
                    "subagentId": name, "message": text.as_str(),
                }));
                self.telling.insert(id, (name.to_owned(), text));
            }
            SubagentOrder::Stop => {
                of.ended = Some(TurnOutcome::Stopped);
                moment.send(json!({ "type": "cancel_subagent", "subagentId": name }));
            }
        }
        self.listen(moment);
    }

    /// Tells what the one of this name did so far, or asks for it: after
    /// what it does is told, so that nothing is missed between the two.
    fn follow(&mut self, name: &str, moment: &mut Moment, tell: &mut impl FnMut(Event)) {
        self.listen(moment);
        let Some(of) = self.by_name.get_mut(name) else {
            return;
        };
        let past = match &of.kept {
            Some(kept) => kept.clone(),
            None if moment.pipe.is_some() => return of.ask(name, moment),
            None => Err(GONE.into()),
        };
        of.followed = match past {
            // It may be given more to do.
            Ok(_) => Followed::Live(Live::default()),
            Err(_) => Followed::No,
        };
        tell(did(name, Event::Remembered(past)));
    }

    /// Takes in what the process said; whether it was of one of them.
    pub(super) fn said(
        &mut self,
        said: &Value,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let payload = &said["payload"];
        match said["type"].as_str() {
            Some("subagent_lifecycle") => {
                let name = payload["id"].as_str().unwrap_or_default();
                let of = self.by_name.entry(name.to_owned()).or_default();
                match payload["status"].as_str() {
                    Some("started") => {
                        of.ended = None;
                        of.kept = None;
                        if let Followed::Live(live) = &mut of.followed {
                            *live = Live::default();
                        }
                        tell(news(name, News::Began));
                    }
                    status => {
                        let why = match &of.followed {
                            Followed::Live(live) => live.complaint.clone(),
                            _ => None,
                        };
                        let outcome = match status {
                            Some("completed") => TurnOutcome::Finished,
                            Some("aborted") => TurnOutcome::Stopped,
                            _ => TurnOutcome::Failed(why.map_or_else(
                                || "It could not finish its task.".into(),
                                SharedString::from,
                            )),
                        };
                        of.end(name, outcome, tell);
                        of.ask(name, moment);
                        self.ended_at = Some(moment.now);
                    }
                }
                self.listen(moment);
            }
            Some("subagent_progress") => {
                let progress = &payload["progress"];
                let name = progress["id"].as_str().unwrap_or_default();
                // What it was given is the task without OMP's own words.
                let given = payload["assignment"].as_str().or(payload["task"].as_str());
                if let Some(of) = self.by_name.get_mut(name) {
                    let about = progress["description"].as_str().unwrap_or_default();
                    let whole = given.unwrap_or_default().trim();
                    if of.task.about.as_str() != about || of.task.whole.as_str() != whole {
                        let task = Task {
                            about: about.to_owned().into(),
                            whole: whole.to_owned().into(),
                        };
                        of.task = task.clone();
                        tell(news(name, News::Tasked(task)));
                    }
                    let used = progress["recentTools"][0]["endMs"].as_i64();
                    if used.is_some() && used != of.used {
                        of.used = used;
                        tell(news(name, News::Used));
                    }
                }
            }
            Some("subagent_event") => {
                let name = payload["id"].as_str().unwrap_or_default();
                if let Some(of) = self.by_name.get_mut(name)
                    && of.ended.is_none()
                {
                    let event = &payload["event"];
                    match &mut of.followed {
                        Followed::No => {}
                        Followed::Awaited(since) => since.push(event.clone()),
                        Followed::Live(live) => {
                            live.said(event, &self.folder, moment, &mut |event| {
                                tell(did(name, event));
                            });
                        }
                    }
                }
            }
            Some("response") => return self.answered(said, moment, tell),
            _ => return false,
        }
        true
    }

    /// Takes in the answer to a command; whether it was about one of them.
    fn answered(
        &mut self,
        said: &Value,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let id = said["id"].as_str().unwrap_or_default();
        let why = (said["success"] != true).then(|| {
            let why = said["error"].as_str().unwrap_or("OMP refused.");
            SharedString::from(why.to_owned())
        });
        if let Some((name, text)) = self.telling.remove(id) {
            tell(news(
                &name,
                match why {
                    None => News::Told(text),
                    Some(why) => News::Refused { text, why },
                },
            ));
            return true;
        }
        let Some(name) = id.strip_prefix(PAST) else {
            return false;
        };
        let Some(of) = self.by_name.get_mut(name) else {
            return true;
        };
        of.asked -= 1;
        // The answer after it has more.
        if of.asked > 0 {
            return true;
        }
        let awaited = matches!(of.followed, Followed::Awaited(_));
        if let Some(why) = why {
            if awaited {
                of.followed = Followed::No;
                tell(did(name, Event::Remembered(Err(why))));
            }
            return true;
        }
        if awaited || of.ended.is_some() {
            // The `messages` beside them lack what woke it.
            let entries = said["data"]["entries"].as_array().into_iter().flatten();
            let messages: Vec<&Value> = entries.filter_map(history::message).collect();
            of.remember(name, &messages, &self.folder, moment, tell);
        }
        true
    }

    /// The process is gone, and those that worked in it with it.
    pub(super) fn gone(&mut self, outcome: &TurnOutcome, tell: &mut impl FnMut(Event)) {
        for (name, text) in std::mem::take(&mut self.telling).into_values() {
            let why = "Its process ended.".into();
            tell(news(&name, News::Refused { text, why }));
        }
        self.ended_at = None;
        for (name, of) in &mut self.by_name {
            of.end(name, outcome.clone(), tell);
            of.asked = 0;
            if of.kept.is_none() {
                of.kept = Some(Err(GONE.into()));
                if matches!(of.followed, Followed::Awaited(_)) {
                    of.followed = Followed::No;
                    tell(did(name, Event::Remembered(Err(GONE.into()))));
                }
            }
        }
    }

    /// Asks for all that they say and do, or no longer for it.
    fn listen(&mut self, moment: &Moment) {
        let mut all = self.by_name.values();
        let events = all.any(|of| of.ended.is_none() && !matches!(of.followed, Followed::No));
        if events != self.events {
            self.events = events;
            let level = if events { "events" } else { "progress" };
            moment.send(json!({ "type": "set_subagent_subscription", "level": level }));
        }
    }
}

impl Subagent {
    /// It ended, unless it had before.
    fn end(&mut self, name: &str, outcome: TurnOutcome, tell: &mut impl FnMut(Event)) {
        if self.ended.is_none() {
            self.ended = Some(outcome.clone());
            tell(did(name, Event::TurnEnded(outcome)));
        }
    }

    fn ask(&mut self, name: &str, moment: &Moment) {
        self.asked += 1;
        moment.send(json!({
            "id": format!("{PAST}{name}"), "type": "get_subagent_messages", "subagentId": name,
        }));
    }

    /// Takes in what it said so far: tells it where that is awaited, with
    /// what was said since and is not in it, and keeps it once it ended.
    fn remember(
        &mut self,
        name: &str,
        messages: &[&Value],
        folder: &str,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) {
        let numbers = &mut *moment.numbers;
        let of_all = messages.iter().copied();
        let told = history::past(of_all, folder, moment.epoch, || numbers.next());
        let history::Told {
            mut past,
            open,
            woken,
        } = told;
        // Whether it ended is not for its messages to say, but when, and
        // why it failed.
        let last = past.pop_if(|past| {
            matches!(
                past,
                Past::Event {
                    event: Event::TurnEnded(_),
                    ..
                }
            )
        });
        if let Some(ended) = &self.ended {
            let (at, event) = match (last, ended) {
                (
                    Some(Past::Event {
                        at,
                        event: event @ Event::TurnEnded(TurnOutcome::Failed(_)),
                    }),
                    TurnOutcome::Failed(_),
                ) => (at, event),
                (Some(Past::Event { at, .. }), _) => (at, Event::TurnEnded(ended.clone())),
                _ => (moment.now, Event::TurnEnded(ended.clone())),
            };
            past.push(Past::Event { at, event });
        } else if let Some(at) = woken {
            // It ended before, and has not said anything since.
            past.extend(last);
            let event = Event::Woke;
            past.push(Past::Event { at, event });
        }
        // The first message is its task: it began with that.
        let first = messages.first().and_then(|of| history::time(of));
        let began = first.map(|time| Past::Event {
            at: time - moment.epoch,
            event: Event::Woke,
        });
        let past: Vec<Past> = began.into_iter().chain(past).collect();
        if self.ended.is_some() {
            self.kept = Some(Ok(past.clone()));
        }
        let Followed::Awaited(since) = &mut self.followed else {
            return;
        };
        let since = std::mem::take(since);
        let mut live = Live {
            calls: open,
            ..Live::default()
        };
        tell(did(name, Event::Remembered(Ok(past))));
        if self.ended.is_none() {
            for event in since.iter().filter(|event| !tells(messages, event)) {
                live.said(event, folder, moment, &mut |event| tell(did(name, event)));
            }
        }
        self.followed = Followed::Live(live);
    }
}

/// Whether `messages` have what `event` tells of: the message it is a part
/// of, or what came of the call it is of.
fn tells(messages: &[&Value], event: &Value) -> bool {
    let (at, call) = (&event["message"]["timestamp"], &event["toolCallId"]);
    messages.iter().any(|message| {
        let same = !at.is_null() && message["role"] == event["message"]["role"];
        same && message["timestamp"] == *at || !call.is_null() && message["toolCallId"] == *call
    })
}

impl Live {
    /// Takes in what it said or did.
    fn said(
        &mut self,
        said: &Value,
        folder: &str,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) {
        let message = &said["message"];
        match said["type"].as_str() {
            Some("message_start") if message["role"] == "assistant" => {
                (self.block, self.told) = (0, 0);
            }
            Some("message_update") => self.written(&message["content"], tell),
            Some("message_end") if message["role"] == "assistant" => {
                self.written(&message["content"], tell);
                if self.told > 0 {
                    tell(Event::TextEnded);
                }
                self.complaint = message["errorMessage"].as_str().map(str::to_owned);
                if let Some(spent) = spent(message) {
                    tell(Event::Spent(spent));
                }
            }
            // Results are written down in the order of their calls, so that of
            // a quick one may be told of before it was followed and not be in
            // its past.
            Some("message_end") if message["role"] == "toolResult" => {
                let id = &message["toolCallId"];
                if id.as_str().is_some_and(|id| self.calls.contains_key(id)) {
                    let ended = json!({
                        "type": "tool_execution_end", "toolCallId": id,
                        "result": message, "isError": message["isError"],
                    });
                    self.called(&ended, folder, moment, tell);
                }
            }
            Some(
                "tool_execution_start"
                | "tool_execution_update"
                | "tool_stream_update"
                | "tool_execution_end",
            ) => self.called(said, folder, moment, tell),
            _ => {}
        }
    }

    /// Takes in what a tool does. A call its past has begins no more.
    fn called(
        &mut self,
        said: &Value,
        folder: &str,
        moment: &mut Moment,
        tell: &mut impl FnMut(Event),
    ) {
        let id = said["toolCallId"].as_str().unwrap_or_default();
        let kind = &said["type"];
        if *kind == "tool_execution_start" && self.calls.contains_key(id) {
            return;
        }
        let (now, numbers) = (moment.now, &mut *moment.numbers);
        called(&mut self.calls, now, false, said, folder, numbers, tell);
        if *kind == "tool_execution_end" {
            self.calls.remove(id);
        }
    }

    /// Tells what is new in the message it writes, whose blocks are
    /// `content`. The message comes whole each time, and may be ahead of the
    /// words OMP says are new: what was told is counted here. So one that
    /// was half written as it was followed is whole, too.
    fn written(&mut self, content: &Value, tell: &mut impl FnMut(Event)) {
        let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
        while let Some(block) = blocks.get(self.block) {
            let (text, chunk): (_, fn(String) -> Event) = match block["type"].as_str() {
                Some("thinking") => (&block["thinking"], Event::ThinkingChunk),
                _ => (&block["text"], Event::TextChunk),
            };
            let text = text.as_str().unwrap_or_default();
            if let Some(more) = text.get(self.told..).filter(|more| !more.is_empty()) {
                tell(chunk(more.to_owned()));
                self.told = text.len();
            }
            if self.block + 1 == blocks.len() {
                return;
            }
            if self.told > 0 {
                tell(Event::TextEnded);
            }
            (self.block, self.told) = (self.block + 1, 0);
        }
    }
}
