//! OMP behind the boundary to the agents ([`crate::agent`]): the threads'
//! processes, what each is told, and what it says as [`Event`]s.
//!
//! A thread has a process ([`process`]) from when something is first typed to
//! it or asked of it, and gives it up once it rested for [`RESTS`]: each takes
//! some hundred megabytes. The conversation is OMP's to keep. The app knows it
//! by the session's id, and a later process goes on with it.
//!
//! What a process runs with is told as it starts. Another model or effort is
//! set in the one that runs; another folder or permission needs a new one,
//! which waits until the old one has let go of the session: two processes
//! that write to one make two of it.

mod approvals;
mod asking;
mod brought;
mod calls;
pub(crate) mod capri;
pub(crate) mod commands;
mod context;
mod form;
mod guard;
pub(crate) mod history;
mod home;
pub(crate) mod lines;
mod links;
mod local;
pub(crate) mod offers;
pub(crate) mod own;
pub(crate) mod power;
pub(crate) mod process;
mod reading;
pub(crate) mod sessions;
mod side_questions;
pub(crate) mod skills;
pub(crate) mod sound;
mod spending;
mod steering;
mod subagents;
#[cfg(test)]
mod tests;
pub(crate) mod titles;
mod told;
pub(crate) mod tools;
pub(crate) mod voice;
pub(crate) mod voice_engines;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use self::asking::{Asked, Awaited};
use self::calls::{Called, called};
use self::context::{Asking, PARTS};
use self::guard::Way;
use self::local::{Local, Room};
use self::process::{Frame, Line, Pipe, Programs};
use self::side_questions::SideQuestions;
use self::steering::Steering;
use self::subagents::{Moment, Subagents};
use self::titles::TITLE;
use crate::agent::{
    Ability, Brought, Command, Event, Millis, Order, Past, Permission, Report, RequestId,
    SideOrder, Spent, ThreadId, TurnOutcome, TurnSetup,
};
use crate::agents::{Facts, Heard, Numbers};
use crate::speed::Speed;

pub(crate) const FACTS: Facts = Facts {
    name: "OMP",
    abilities: &[
        Ability::Steer,
        Ability::AskOnSide,
        Ability::Subagents,
        Ability::SpendingLimit,
        Ability::Commands,
        Ability::Compact,
        Ability::ContextParts,
        Ability::ManageSkills,
        Ability::Limits,
        Ability::Titles,
    ],
    permissions: &Permission::ALL,
    no_others: "",
    refused: commands::REFUSED,
};

/// How long a call that may have to be asked for is held back, for the
/// question to come before it.
const HELD: Millis = 300;
/// How long a process stays with nothing to do.
const RESTS: Millis = 10 * 60_000;
/// The events a process is to tell of. It tells of requests and answers
/// whether or not they are asked for.
const HEARD: [&str; 16] = [
    "agent_start",
    "agent_end",
    "message_update",
    "message_end",
    "tool_execution_start",
    "tool_execution_update",
    "tool_execution_end",
    "tool_stream_update",
    "todo_updated",
    "auto_retry_start",
    "auto_compaction_start",
    "auto_compaction_end",
    "manual_compaction_start",
    "manual_compaction_end",
    "retry_fallback_applied",
    "notice",
];

// The commands whose answers matter, by their ids.
const STATE: &str = "state";
const MODEL: &str = "model";
const EFFORT: &str = "effort";
const PAST: &str = "past";
/// The same page by page, where it is too much for one answer.
const PAGES: &str = "pages";
/// How much room there is after that.
const ROOM: &str = "room";
const STOP: &str = "stop";
/// Ends what it began by itself, with more access than it may have now.
const CUT: &str = "cut";
/// Has the next process go on with that.
const RESUME: &str = "resume";

pub(crate) struct Omp {
    programs: Arc<dyn Programs>,
    /// Takes what the processes say to whoever gives it to [`Omp::take`].
    heard: UnboundedSender<Heard>,
    links: BTreeMap<ThreadId, Link>,
    /// The agents the threads' own handed work to: they are known for longer
    /// than the process they ran in.
    subagents: BTreeMap<ThreadId, Subagents>,
    /// When the app started, in milliseconds of the system's clock.
    epoch: Millis,
    numbers: Numbers,
}

/// The process of a thread.
struct Link {
    run: u32,
    /// None once it is to end.
    pipe: Option<Box<dyn Pipe>>,
    /// What it runs with.
    setup: TurnSetup,
    /// It told of its state.
    ready: bool,
    /// What it is to run with is on its way to it.
    setting: bool,
    /// A turn was stopped, and what it still says is of that one.
    muted: bool,
    /// The message that is to be sent once all that is settled.
    waiting: Option<Message>,
    turn: Option<Turn>,
    /// What was sent for that turn while it runs.
    steering: Steering,
    side: SideQuestions,
    /// The last message was sent to the model, as far as is known.
    taken: bool,
    /// The command that turn is of, where it is one.
    local: Option<Local>,
    /// It made room, and is asked how much.
    room: Option<Room>,
    /// What it is to run with, which is less than it may do now: another takes
    /// its place once nothing works in it any more.
    lowered: Option<TurnSetup>,
    /// Something woke the agent that it is to go on with, but not in this
    /// process, or not yet.
    resumes: bool,
    /// It is to be asked for the past.
    wants_past: bool,
    /// The messages of the past told so far, while they come.
    past: Option<Vec<Value>>,
    /// The tools it called in this turn, by the ids it gave them.
    calls: HashMap<String, Called>,
    asked: HashMap<RequestId, Asked>,
    /// It has work left that goes on without a turn.
    busy: bool,
    /// Since when it has nothing to do.
    rests_since: Millis,
    /// The user is to say first whether code of the folder may run.
    held: Option<Brought>,
    /// The last thing it said went wrong.
    complaint: Option<String>,
    /// It said in this turn that no more is sent, as the limit is reached.
    capped: Option<String>,
    /// What was taken off its limits as it began.
    spent_before: f64,
    /// What fills the model's context is asked.
    asking: Asking,
    /// What a command said meanwhile that may be the answer to that, or of
    /// the user's command: the next response tells.
    unread: Option<String>,
    /// It writes a title, and has not said yet that it did.
    titling: bool,
}

struct Message {
    id: String,
    text: String,
    files: Vec<String>,
    setup: TurnSetup,
}

enum Turn {
    /// Of the prompt with this id, whose result ends it.
    Prompted(String),
    /// Begun by the agent itself.
    Own,
}

impl Omp {
    pub(crate) fn new(
        programs: Arc<dyn Programs>,
        heard: UnboundedSender<Heard>,
        epoch: Millis,
    ) -> Self {
        Self {
            programs,
            heard,
            links: BTreeMap::new(),
            subagents: BTreeMap::new(),
            epoch,
            numbers: Numbers::default(),
        }
    }

    /// The system's clock was set anew: the app started at `epoch` by it.
    pub(crate) fn clock_set(&mut self, epoch: Millis) {
        self.epoch = epoch;
    }

    /// Whether the thread has a process, or one is about to begin.
    pub(crate) fn runs(&self, thread: ThreadId) -> bool {
        self.links.contains_key(&thread)
    }

    /// The past of a session of which that is `kept` ([`crate::kept`]), after its
    /// title is told.
    pub(crate) fn past(
        &mut self,
        kept: &Value,
        folder: &str,
        tell: &mut impl FnMut(Event),
    ) -> Vec<Past> {
        titles::told(&kept["title"], tell);
        let numbers = &mut self.numbers;
        let entries = history::branch(kept);
        history::past(entries, folder, self.epoch, || numbers.next()).past
    }

    /// The thread is to have a process for what comes next. The one it has stays,
    /// whatever that runs with, and is kept for as long again.
    fn ready(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: &TurnSetup,
        tell: &mut impl FnMut(Event),
    ) {
        if let Some(link) = self.links.get_mut(&thread) {
            link.rests_since = now;
            return;
        }
        match self.link(now, thread, setup) {
            Ok(link) => tell(link.runs_with()),
            Err(why) => log::info!("618code: OMP is not there before a message: {why}"),
        }
    }

    /// Takes a command for the agent of a thread. What it has to say of
    /// that at once is added to `reports`.
    pub(crate) fn order(&mut self, now: Millis, order: Order, reports: &mut Vec<Report>) {
        let Order { thread, command } = order;
        let starts = matches!(
            command,
            Command::Remember(_)
                | Command::Prompt { .. }
                | Command::TellContext(_)
                | Command::Side(SideOrder::Remember(_) | SideOrder::Ask { .. })
        );
        let mut tell = |event| {
            reports.push(Report {
                thread,
                at: now,
                event,
            });
        };
        match command {
            Command::Remember(setup) => match self.link(now, thread, &setup) {
                Ok(link) => {
                    link.wants_past = true;
                    link.go_on();
                    tell(link.runs_with());
                }
                Err(why) => tell(Event::Remembered(Err(why.into()))),
            },
            Command::Ready(setup) => self.ready(now, thread, &setup, &mut tell),
            Command::Prompt { text, files, setup } => {
                let id = format!("prompt-{}", self.numbers.next());
                match self.link(now, thread, &setup) {
                    Ok(link) => {
                        // It answers that with what woke it in mind.
                        link.resumes = false;
                        link.calls.clear();
                        link.complaint = None;
                        link.turn = Some(Turn::Prompted(id.clone()));
                        link.steering = Steering::new(false);
                        let text = commands::worded(&text);
                        link.local = Local::of(&text);
                        link.waiting = Some(Message {
                            id,
                            text,
                            files: files.iter().map(ToString::to_string).collect(),
                            setup,
                        });
                        link.go_on();
                    }
                    Err(why) => {
                        tell(Event::NotTaken);
                        tell(Event::TurnEnded(TurnOutcome::Failed(why.into())));
                    }
                }
            }
            Command::Steer {
                message,
                text,
                files,
            } => match self.links.get_mut(&thread) {
                Some(link) => {
                    let text = commands::worded(&text);
                    let files = files.iter().map(ToString::to_string).collect();
                    link.steer(message, text, files, &mut self.numbers, &mut tell);
                }
                None => tell(Event::NotSteered(message)),
            },
            Command::TakeBack(message) => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.take_back(now, message, &mut tell);
                }
            }
            Command::Stop => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.stop(now, &mut tell);
                }
            }
            Command::Decide { request, decision } => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.decide(request, decision, &mut tell);
                }
            }
            Command::Reply { request, text } => {
                if let Some(link) = self.links.get_mut(&thread)
                    && let Some(question) = link.reply(request, &text, &mut self.numbers)
                {
                    tell(Event::QuestionAsked(question));
                }
            }
            Command::Subagent { name, order } => {
                let link = self.links.get(&thread);
                let mut moment = Moment {
                    now,
                    epoch: self.epoch,
                    numbers: &mut self.numbers,
                    pipe: link.and_then(|link| link.pipe.as_deref()),
                };
                if let Some(subagents) = self.subagents.get_mut(&thread) {
                    subagents.order(&name, order, &mut moment, &mut tell);
                }
            }
            Command::TellContext(setup) => match self.link(now, thread, &setup) {
                Ok(link) => {
                    // One question is enough, and has the one answer.
                    if link.asking == Asking::No {
                        link.asking = Asking::Soon;
                    }
                    link.go_on();
                }
                Err(why) => tell(Event::ContextTold(Err(why.into()))),
            },
            Command::Title => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.ask_title();
                }
            }
            Command::Side(order) => self.side(now, thread, order, &mut tell),
            Command::Permit(setup) => self.permit(now, thread, setup, &mut tell),
            Command::Trust(trust) => self.trust(now, thread, trust, &mut tell),
            Command::Leave => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.stop(now, &mut tell);
                }
                self.links.remove(&thread);
                self.subagents.remove(&thread);
            }
        }
        // It waits with the others for what was asked already.
        if starts
            && let Some(link) = self.links.get(&thread)
            && let Some(asked) = &link.held
        {
            tell(Event::Brings(asked.clone()));
        }
    }

    /// Takes in what a process said, and adds what that is to `reports`.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, reports: &mut Vec<Report>) {
        let Heard {
            thread, run, frame, ..
        } = heard;
        let Some(link) = self.links.get_mut(&thread).filter(|link| link.run == run) else {
            return;
        };
        let mut report = |event| {
            reports.push(Report {
                thread,
                at: now,
                event,
            });
        };
        let of = link.spending();
        let mut tell = |event| spending::told(event, of, &mut report);
        let subagents = self.subagents.get_mut(&thread);
        let subagents = subagents.expect("they are known as it starts");
        match frame {
            // The process can begin.
            Frame::Said(said) if link.pipe.is_none() && links::found(&said).is_some() => {
                let found = links::found(&said).expect("it is");
                let mut link = self.links.remove(&thread).expect("it was there");
                let begun = match found.way {
                    // Nothing is sent yet: that is asked as something is.
                    Ok(Way::Asks { .. }) if !link.has_work() => return,
                    Ok(Way::Asks {
                        files,
                        mark,
                        has_commands,
                    }) => {
                        let asked = guard::question(files, mark, has_commands);
                        tell(Event::Brings(asked.clone()));
                        link.held = Some(asked);
                        self.links.insert(thread, link);
                        return;
                    }
                    Ok(Way::Goes { within, args }) => {
                        let setup = link.setup.clone();
                        self.begin(now, thread, setup, found.spent, &within, args)
                    }
                    Err(why) => Err(why),
                };
                self.follow(thread, link, begun, &mut tell);
            }
            // It gave way to the next one, which is told all there is to do: of
            // what it still says nothing holds for that.
            Frame::Said(_) if link.pipe.is_none() => {}
            Frame::Said(said) => {
                let mut moment = Moment {
                    now,
                    epoch: self.epoch,
                    numbers: &mut self.numbers,
                    pipe: link.pipe.as_deref(),
                };
                if subagents.said(&said, &mut moment, &mut tell) {
                    link.rests_since = now;
                } else {
                    link.said(now, &said, self.epoch, &mut self.numbers, &mut tell);
                }
                process::let_go(said);
                self.settle(now, thread, &mut tell);
            }
            Frame::Gone(complaint) => {
                let mut link = self.links.remove(&thread).expect("it was there");
                if link.pipe.is_none() {
                    // It was to end, for one with another setup to begin.
                    let why = "What the thread may do or cost changed, which ended it.";
                    subagents.gone(&TurnOutcome::Failed(why.into()), &mut tell);
                    link.side.goes_on(why, &mut tell);
                    let begun = self.start(now, thread, link.setup.clone());
                    self.follow(thread, link, begun, &mut tell);
                    return;
                }
                if link.lowered.is_some() {
                    tell(Event::RunsWith(None));
                }
                let why = SharedString::from(link.complaint.take().unwrap_or(complaint));
                subagents.gone(&TurnOutcome::Failed(why.clone()), &mut tell);
                link.parts_lost(&why, &mut tell);
                link.side.gone(&why, &mut tell);
                if link.wants_past || link.past.is_some() {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if link.turn.is_some() {
                    if link.waiting.is_some() {
                        tell(Event::NotTaken);
                    }
                    let outcome = if link.steering.stopping {
                        TurnOutcome::Stopped
                    } else {
                        TurnOutcome::Failed(why)
                    };
                    link.gives_up(&mut tell);
                    tell(Event::TurnEnded(outcome));
                }
            }
        }
    }

    /// Lets go of the processes that rested for long enough, and tells of
    /// the calls nobody was asked about. To be called now and then.
    pub(crate) fn tidy(&mut self, now: Millis, reports: &mut Vec<Report>) {
        for (&thread, link) in &mut self.links {
            let asked: Vec<&str> = link
                .asked
                .values()
                .filter_map(|asked| match &asked.answer {
                    Awaited::Approval { call, .. } => Some(call.as_str()),
                    _ => None,
                })
                .collect();
            for (id, called) in &mut link.calls {
                let long = called.held.is_some_and(|since| now - since >= HELD);
                if long && !asked.contains(&id.as_str()) {
                    called.begin(&mut |event| {
                        reports.push(Report {
                            thread,
                            at: now,
                            event,
                        });
                    });
                }
            }
        }
        let lowered = self.links.iter().filter(|(_, link)| link.lowered.is_some());
        for thread in lowered.map(|(&thread, _)| thread).collect::<Vec<_>>() {
            self.settle(now, thread, &mut |event| {
                reports.push(Report {
                    thread,
                    at: now,
                    event,
                });
            });
        }
        let subagents = &self.subagents;
        self.links.retain(|thread, link| {
            let works = subagents.get(thread).is_some_and(Subagents::work);
            works || !link.rests() || now - link.rests_since < RESTS
        });
    }
}

/// How the turn that ends with an agent's `message` ended.
fn outcome(message: &Value) -> TurnOutcome {
    match message["stopReason"].as_str() {
        Some("error") => {
            let why = message["errorMessage"].as_str();
            TurnOutcome::Failed(why.unwrap_or("The model failed.").to_owned().into())
        }
        // A call that nothing came after: the app closed on it.
        Some("aborted" | "toolUse") => TurnOutcome::Stopped,
        _ => TurnOutcome::Finished,
    }
}

/// What the request took that an agent's `message` answers, where it says.
/// OMP's `input` is only what was neither read from the cache nor written to
/// it: what the model was given is the three together. Its `duration` is from
/// when the request was sent until the answer was whole, and `ttft` until the
/// first token of any kind. Of one that was cut off no time is told, as nothing
/// is of the one that a stop ends.
fn spent(message: &Value) -> Option<Spent> {
    let usage = &message["usage"];
    let tokens = |of: &str| usage[of].as_u64().unwrap_or_default();
    let cached = tokens("cacheRead");
    let written = tokens("output");
    let whole = message["stopReason"] != "aborted";
    let time = |of: &str| message[of].as_f64().unwrap_or_default() as u32;
    let speed = whole.then(|| Speed::of(written, time("duration"), time("ttft")));
    let spent = Spent {
        given: tokens("input") + cached + tokens("cacheWrite"),
        cached,
        written,
        cost: usage["cost"]["total"].as_f64().unwrap_or_default(),
        speed: speed.unwrap_or_default(),
    };
    (spent != Spent::default()).then_some(spent)
}

impl Link {
    fn new(run: u32, pipe: Option<Box<dyn Pipe>>, setup: TurnSetup, now: Millis) -> Self {
        Self {
            run,
            pipe,
            setup,
            ready: false,
            setting: false,
            muted: false,
            waiting: None,
            turn: None,
            steering: Steering::default(),
            side: SideQuestions::default(),
            taken: false,
            local: None,
            room: None,
            lowered: None,
            resumes: false,
            wants_past: false,
            past: None,
            calls: HashMap::new(),
            asked: HashMap::new(),
            busy: false,
            rests_since: now,
            held: None,
            complaint: None,
            capped: None,
            spent_before: 0.0,
            asking: Asking::No,
            unread: None,
            titling: false,
        }
    }

    fn send(&self, line: Value) {
        if let Some(pipe) = &self.pipe {
            pipe.send(Line::Json(line));
        }
    }

    /// Whether there is one, and it can be told what to do.
    fn hears(&self) -> bool {
        self.ready && self.pipe.is_some()
    }

    /// Whether it could go without anyone missing it.
    fn rests(&self) -> bool {
        !self.busy && self.is_free()
    }

    /// The same, but for what its agent left running.
    fn is_free(&self) -> bool {
        self.pipe.is_some()
            && self.turn.is_none()
            && !self.wants_past
            && self.past.is_none()
            && self.asking == Asking::No
            && self.side_rest()
    }

    /// Does the next thing it is to do, if it can now.
    fn go_on(&mut self) {
        self.ask_parts();
        self.go_on_side();
        if !self.hears() || self.setting || self.muted {
            return;
        }
        if std::mem::take(&mut self.wants_past) {
            self.past = Some(Vec::new());
            self.send(json!({ "id": PAST, "type": "get_entries" }));
        }
        let Some(Message { setup, .. }) = &self.waiting else {
            if self.lowered.is_none() && std::mem::take(&mut self.resumes) {
                self.busy = true;
                self.send(json!({ "id": RESUME, "type": "resume" }));
            }
            return self.send_steers();
        };
        let (model, effort) = (setup.model.clone(), setup.effort);
        // With none named it runs OMP's own.
        if !model.is_empty() && model != self.setup.model {
            let (provider, id) = model.split_once('/').unwrap_or(("", &model));
            self.send(json!({
                "id": MODEL, "type": "set_model",
                "provider": provider, "modelId": id, "thinkingLevel": effort.slug(),
            }));
            self.setup.model = model;
            self.setup.effort = effort;
            self.setting = true;
        } else if !model.is_empty() && effort != self.setup.effort {
            self.send(json!({
                "id": EFFORT, "type": "set_thinking_level", "level": effort.slug(),
            }));
            self.setup.effort = effort;
            self.setting = true;
        } else if let Some(pipe) = &self.pipe
            && let Some(message) = self.waiting.take()
        {
            self.taken = false;
            pipe.send(Line::Prompt {
                id: message.id,
                text: message.text,
                files: message.files,
                steers: false,
            });
            self.send_steers();
        }
    }

    fn stop(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        if self.turn.is_none() {
            return;
        }
        if self.steering.stopping {
            // Once more: it ends without waiting for OMP to say so.
            self.steering = Steering::default();
            self.muted = true;
        } else if self.stops_later() {
            return;
        } else {
            let told = self.gives_up(tell);
            // One that was not sent has nothing to be stopped.
            if self.waiting.take().is_none() {
                self.muted = true;
                self.send(json!({ "id": STOP, "type": "abort" }));
            }
            if told {
                tell(Event::TurnEnded(TurnOutcome::Stopped));
            }
        }
        self.asked.clear();
        (self.turn, self.local, self.room) = (None, None, None);
        self.rests_since = now;
    }

    /// Takes in what it said.
    fn said(
        &mut self,
        now: Millis,
        said: &Value,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let kind = said["type"].as_str().unwrap_or_default();
        match kind {
            "response" if self.side_answered(now, said, epoch, tell) => return,
            "response" => return self.answered(now, said, epoch, numbers, tell),
            "btw_delta" | "btw_record" => return self.side_said(now, said, tell),
            commands::TOLD => {
                tell(Event::Slashes(commands::read(&said["commands"])));
                return;
            }
            "session_info_update" => return titles::told(&said["title"], tell),
            "command_output" if self.title_told(&said["text"]) => return,
            "command_output"
                if self.parts_told(now, said["text"].as_str().unwrap_or_default(), tell) =>
            {
                return;
            }
            "session_settled" => {
                self.busy = false;
                self.rests_since = now;
                return;
            }
            "notice" if spending::warns(said) => {
                if self.setup.limits.warn.is_some() {
                    tell(Event::LimitNear);
                }
                return;
            }
            "notice" => {
                let says = said["message"].as_str().unwrap_or_default();
                if spending::stops(said) {
                    self.capped = Some(says.to_owned());
                } else if said["level"] == "error" && said["source"] != side_questions::SOURCE {
                    self.complaint = Some(says.to_owned());
                }
                log::info!("618code: OMP says: {says}");
                return;
            }
            _ if self.muted => return,
            // What woke it is written down: the next process goes on with it.
            "agent_start" if self.turn.is_none() && self.lowered.is_some() => {
                (self.busy, self.resumes) = (true, true);
                self.send(json!({ "id": CUT, "type": "abort" }));
                return;
            }
            "agent_start" => {
                self.begins(now, tell);
                (self.busy, self.taken) = (true, true);
                if self.turn.is_none() {
                    self.capped = None;
                    self.calls.clear();
                    self.turn = Some(Turn::Own);
                    self.steering = Steering::new(true);
                    tell(Event::Woke);
                }
                return;
            }
            // What is still said between two turns is of none.
            _ if self.turn.is_none() => return,
            "message_end" if self.steered(&said["message"], tell) => return,
            "message_update" | "message_end" | "tool_execution_start" => self.wakes(tell),
            _ => {}
        }
        match kind {
            "prompt_result" => {
                if self.steer_over(now, &said["id"], said["status"] == "aborted", tell) {
                    return;
                }
                let ours = matches!(&self.turn, Some(Turn::Prompted(id)) if said["id"] == **id);
                if ours {
                    self.busy = said["sessionSettled"] == false;
                    let outcome = match said["status"].as_str() {
                        Some("aborted") => TurnOutcome::Stopped,
                        Some("error") => {
                            let why = said["error"]["message"].as_str();
                            TurnOutcome::Failed(why.unwrap_or("OMP failed.").to_owned().into())
                        }
                        _ => TurnOutcome::Finished,
                    };
                    self.end(now, outcome, tell);
                }
            }
            "agent_end" => {
                if matches!(self.turn, Some(Turn::Own)) && said["yielded"] != false {
                    let last = said["messages"].as_array().and_then(|all| all.last());
                    let answered = last.is_some_and(|last| last["stopReason"] == "stop");
                    let outcome = match (last, self.complaint.take(), self.capped.take()) {
                        // Whatever it was at: only an answer was still whole.
                        (_, _, Some(why)) if !answered => TurnOutcome::Failed(why.into()),
                        // It was not answered.
                        (Some(last), Some(why), _) if last["role"] == "user" => {
                            TurnOutcome::Failed(why.into())
                        }
                        (last, ..) => last.map_or(TurnOutcome::Finished, outcome),
                    };
                    self.end(now, outcome, tell);
                }
            }
            "message_update" => update(&said["assistantMessageEvent"], tell),
            "message_end" => {
                self.reworded(&said["message"], epoch, tell);
                let used = said["message"]["usage"]["totalTokens"].as_u64();
                if let Some(used @ 1..) = used {
                    tell(Event::ContextChanged { used: used as u32 });
                }
                if let Some(spent) = spent(&said["message"]) {
                    tell(Event::Spent(spent));
                }
            }
            "command_output" => {
                self.printed(now, said["text"].as_str().unwrap_or_default(), tell);
            }
            "todo_updated" => {
                if let Some(plan) = tools::plan(&said["phases"]) {
                    tell(Event::PlanChanged(plan));
                }
            }
            "auto_retry_start" => {
                let why = said["errorMessage"].as_str().unwrap_or("the model failed");
                tell(Event::Doing(format!("Trying again: {why}").into()));
            }
            "auto_compaction_start" | "manual_compaction_start" => {
                tell(Event::Doing("Summarizing the conversation".into()));
            }
            "auto_compaction_end" | "manual_compaction_end" => self.summed_up(said, tell),
            "retry_fallback_applied" => {
                let to = said["to"].as_str().unwrap_or("another model");
                tell(Event::Doing(format!("Going on with {to}").into()));
            }
            // The stop is not what came of it.
            "tool_execution_end" if self.steering.stopping && said["isError"] == true => {}
            "tool_execution_start"
            | "tool_execution_update"
            | "tool_stream_update"
            | "tool_execution_end" => {
                let asks = self.setup.permission != Permission::Full;
                let folder = &self.setup.folder;
                called(&mut self.calls, now, asks, said, folder, numbers, tell);
            }
            "extension_ui_request" => self.requested(said, numbers, tell),
            _ => {}
        }
    }

    fn end(&mut self, now: Millis, outcome: TurnOutcome, tell: &mut impl FnMut(Event)) {
        if self.ends_later(&outcome) || self.ends_after_steers(&outcome, tell) {
            return;
        }
        (self.turn, self.local) = (None, None);
        self.asked.clear();
        self.rests_since = now;
        tell(Event::TurnEnded(outcome));
    }

    /// Takes in the answer to a command.
    fn answered(
        &mut self,
        now: Millis,
        said: &Value,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let data = &said["data"];
        let id = said["id"].as_str().unwrap_or_default();
        let failed = (said["success"] != true).then(|| {
            let why = said["error"].as_str().unwrap_or("OMP refused.");
            SharedString::from(why.to_owned())
        });
        if id != PARTS && id != TITLE {
            self.unread_is_users(now, tell);
        }
        match id {
            STATE => {
                self.ready = true;
                if let Some(session) = data["sessionId"].as_str() {
                    let session = SharedString::from(session.to_owned());
                    self.setup.session = Some(session.clone());
                    tell(Event::SessionNamed(session));
                }
                titles::told(&data["sessionName"], tell);
                let model = &data["model"];
                if let (Some(provider), Some(id)) =
                    (model["provider"].as_str(), model["id"].as_str())
                {
                    let runs = SharedString::from(format!("{provider}/{id}"));
                    if self.setup.model.is_empty() {
                        tell(Event::ModelNamed(runs.clone()));
                    }
                    self.setup.model = runs;
                }
            }
            MODEL | EFFORT => {
                self.setting = false;
                if let Some(why) = failed {
                    // It runs what it did before, which is not known here.
                    self.setup.model = SharedString::default();
                    if self.waiting.take().is_some() {
                        tell(Event::NotTaken);
                        self.end(now, TurnOutcome::Failed(why), tell);
                    }
                }
            }
            STOP => self.stopped(now, tell),
            CUT | RESUME => {}
            PARTS => self.parts_answered(said, tell),
            // It goes on after that.
            TITLE => {}
            ROOM => self.room_told(now, data, tell),
            PAST => {
                if !self.past_told(now, failed.is_none(), data, epoch, numbers, tell) {
                    return;
                }
            }
            PAGES => {
                if !self.page_told(now, failed, data, epoch, numbers, tell) {
                    return;
                }
            }
            _ => {
                let ours = matches!(&self.turn, Some(Turn::Prompted(prompt)) if prompt == id);
                if !ours {
                    self.steer_answered(now, said, tell);
                    return;
                }
                // A failure is told again as the prompt's result, which then
                // is of no turn.
                if let Some(why) = failed {
                    if !self.taken {
                        tell(Event::NotTaken);
                    }
                    self.end(now, TurnOutcome::Failed(why), tell);
                } else if data["agentInvoked"] == false {
                    self.answered_itself(now, tell);
                }
            }
        }
        self.go_on();
    }
}

/// Takes in more of the message it writes.
fn update(event: &Value, tell: &mut impl FnMut(Event)) {
    let delta = || event["delta"].as_str().unwrap_or_default().to_owned();
    match event["type"].as_str() {
        Some("thinking_delta") => tell(Event::ThinkingChunk(delta())),
        Some("text_delta") => tell(Event::TextChunk(delta())),
        // It may begin the message once more.
        Some("thinking_end" | "text_end" | "start") => tell(Event::TextEnded),
        _ => {}
    }
}
