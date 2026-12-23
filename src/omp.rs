//! OMP behind the boundary to the agents ([`crate::agent`]): the threads'
//! processes, what each is told, and what it says as [`Event`]s.
//!
//! A thread has a process ([`process`]) from when it is first looked at or
//! written to, and gives it up once it rested for [`RESTS`]: each takes some
//! hundred megabytes. The conversation is OMP's to keep. The app knows it by
//! the session's id, and a later process goes on with it.
//!
//! What a process runs with is told as it starts. Another model or effort is
//! set in the one that runs; another folder or permission needs a new one,
//! which waits until the old one has let go of the session: two processes
//! that write to one make two of it.

mod calls;
pub(crate) mod commands;
mod form;
mod history;
mod local;
pub(crate) mod offers;
pub(crate) mod process;
mod subagents;
#[cfg(test)]
mod tests;
mod tools;
pub(crate) mod voice;
pub(crate) mod voice_engines;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use self::calls::{Called, called};
use self::form::Form;
use self::local::{Local, Room};
use self::process::{Frame, Line, Pipe, Programs};
use self::subagents::{Moment, Subagents};
use crate::agent::{
    ApprovalRequest, Command, Decision, Event, Millis, Order, Permission, Question, Report,
    RequestId, Spent, ThreadId, Tool, TurnOutcome, TurnSetup,
};

/// How long a call that may have to be asked for is held back, for the
/// question to come before it.
const HELD: Millis = 300;
/// How long a process stays with nothing to do.
const RESTS: Millis = 10 * 60_000;
/// How many messages of a conversation's past are asked for at once: the
/// most OMP gives.
const PAGE: u32 = 256;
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
/// The same, also of what was summed up since.
const WHOLE: &str = "whole";
/// How much room there is after that.
const ROOM: &str = "room";
const STOP: &str = "stop";

/// Something a process said, and whose it is.
#[derive(Debug)]
pub(crate) struct Heard {
    thread: ThreadId,
    /// The number of the process: an earlier one of the thread has nothing
    /// more to say.
    run: u32,
    frame: Frame,
}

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

/// Numbers that are given once: of processes, calls, requests and prompts.
#[derive(Default)]
struct Numbers(u32);

impl Numbers {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

/// The process of a thread.
struct Link {
    run: u32,
    /// None once it is to end.
    pipe: Option<Box<dyn Pipe>>,
    /// What it runs with.
    setup: TurnSetup,
    /// It told of its state: it can be told what to do.
    ready: bool,
    /// What it is to run with is on its way to it.
    setting: bool,
    /// A turn was stopped, and what it still says is of that one.
    muted: bool,
    /// The message that is to be sent once all that is settled.
    waiting: Option<Message>,
    turn: Option<Turn>,
    /// The command that turn is of, where it is one.
    local: Option<Local>,
    /// It made room, and is asked how much.
    room: Option<Room>,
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
    /// The last thing it said went wrong.
    complaint: Option<String>,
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

/// What it waits for the user to say, by the id it gave that.
struct Asked {
    id: String,
    answer: Awaited,
}

enum Awaited {
    /// The words for each decision, and the id of the call it is of.
    Approval {
        call: String,
        once: String,
        always: Option<String>,
        deny: String,
    },
    /// Yes or no.
    Confirmation,
    /// Any words.
    Words,
    /// One of these goes on with the plan, the last with planning: any
    /// other words are what is to be different in it.
    Plan(Vec<String>),
    Form(Form),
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

    /// Takes a command for the agent of a thread. What it has to say of
    /// that at once is added to `reports`.
    pub(crate) fn order(&mut self, now: Millis, order: Order, reports: &mut Vec<Report>) {
        let Order { thread, command } = order;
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
                }
                Err(why) => tell(Event::Remembered(Err(why.into()))),
            },
            Command::Prompt { text, files, setup } => {
                let id = format!("prompt-{}", self.numbers.next());
                match self.link(now, thread, &setup) {
                    Ok(link) => {
                        link.calls.clear();
                        link.complaint = None;
                        link.turn = Some(Turn::Prompted(id.clone()));
                        link.local = Local::of(&text);
                        link.waiting = Some(Message {
                            id,
                            text: text.to_string(),
                            files: files.iter().map(ToString::to_string).collect(),
                            setup,
                        });
                        link.go_on();
                    }
                    Err(why) => tell(Event::TurnEnded(TurnOutcome::Failed(why.into()))),
                }
            }
            Command::Stop => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.stop(now);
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
            Command::Leave => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.stop(now);
                }
                self.links.remove(&thread);
                self.subagents.remove(&thread);
            }
        }
    }

    /// Takes in what a process said, and adds what that is to `reports`.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, reports: &mut Vec<Report>) {
        let Heard { thread, run, frame } = heard;
        let Some(link) = self.links.get_mut(&thread).filter(|link| link.run == run) else {
            return;
        };
        let mut tell = |event| {
            reports.push(Report {
                thread,
                at: now,
                event,
            });
        };
        let subagents = self.subagents.get_mut(&thread);
        let subagents = subagents.expect("they are known as it starts");
        match frame {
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
            }
            Frame::Gone(complaint) => {
                let link = self.links.remove(&thread).expect("it was there");
                if link.pipe.is_none() {
                    // It was to end, for one with another setup to begin.
                    let why = "The thread's permission changed, which ended it.";
                    subagents.gone(&TurnOutcome::Failed(why.into()), &mut tell);
                    self.follow(now, thread, link, &mut tell);
                    return;
                }
                let why = SharedString::from(link.complaint.unwrap_or(complaint));
                subagents.gone(&TurnOutcome::Failed(why.clone()), &mut tell);
                if link.wants_past || link.past.is_some() {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if link.turn.is_some() {
                    tell(Event::TurnEnded(TurnOutcome::Failed(why)));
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
        let subagents = &self.subagents;
        self.links.retain(|thread, link| {
            let works = subagents.get(thread).is_some_and(Subagents::work);
            works || !link.rests() || now - link.rests_since < RESTS
        });
    }

    /// The process of the thread, to run with `setup`: the one it has or,
    /// where that cannot, another in its place.
    fn link(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: &TurnSetup,
    ) -> Result<&mut Link, String> {
        let fits = |link: &Link| {
            link.setup.permission == setup.permission && link.setup.folder == setup.folder
        };
        match self.links.get_mut(&thread) {
            Some(link) if !fits(link) => {
                // The one after it begins as it is gone.
                link.pipe = None;
                link.ready = false;
                link.wants_past |= link.past.take().is_some();
                let session = link.setup.session.take();
                link.setup = setup.clone();
                link.setup.session = link.setup.session.take().or(session);
            }
            Some(_) => {}
            None => {
                let link = self.start(now, thread, setup.clone())?;
                self.links.insert(thread, link);
            }
        }
        Ok(self.links.get_mut(&thread).expect("it has one now"))
    }

    fn start(&mut self, now: Millis, thread: ThreadId, setup: TurnSetup) -> Result<Link, String> {
        let run = self.numbers.next();
        let heard = self.heard.clone();
        let pipe = self.programs.start(
            &setup.folder,
            &launch(&setup),
            &[],
            Box::new(move |frame| {
                // Nobody listens any more as the app closes.
                let _ = heard.send(Heard { thread, run, frame });
            }),
        )?;
        for line in [
            json!({ "type": "negotiate_protocol", "protocolVersion": 2 }),
            json!({ "type": "set_event_filter", "events": HEARD, "messageUpdates": "delta" }),
            json!({ "type": "set_subagent_subscription", "level": "progress" }),
            json!({ "id": STATE, "type": "get_state" }),
        ] {
            pipe.send(Line::Json(line));
        }
        let subagents = self.subagents.entry(thread).or_default();
        subagents.start(&setup.folder);
        Ok(Link {
            run,
            pipe: Some(pipe),
            setup,
            ready: false,
            setting: false,
            muted: false,
            waiting: None,
            turn: None,
            local: None,
            room: None,
            wants_past: false,
            past: None,
            calls: HashMap::new(),
            asked: HashMap::new(),
            busy: false,
            rests_since: now,
            complaint: None,
        })
    }

    /// Begins the process that `ended` gave way to, with what that was still
    /// to do.
    fn follow(&mut self, now: Millis, thread: ThreadId, ended: Link, tell: &mut impl FnMut(Event)) {
        match self.start(now, thread, ended.setup) {
            Ok(link) => {
                let link = Link {
                    waiting: ended.waiting,
                    turn: ended.turn,
                    local: ended.local,
                    wants_past: ended.wants_past,
                    ..link
                };
                self.links.insert(thread, link);
            }
            Err(why) => {
                let why = SharedString::from(why);
                if ended.wants_past {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if ended.turn.is_some() {
                    tell(Event::TurnEnded(TurnOutcome::Failed(why)));
                }
            }
        }
    }
}

/// What a process is started with.
fn launch(setup: &TurnSetup) -> Vec<String> {
    let permission = match setup.permission {
        Permission::Ask => "always-ask",
        Permission::Edit => "write",
        Permission::Full => "yolo",
    };
    let mut args = vec!["--mode", "rpc-ui", "--approval-mode", permission];
    if !setup.model.is_empty() {
        args.extend(["--model", &setup.model, "--thinking", setup.effort.slug()]);
    }
    if let Some(session) = &setup.session {
        args.extend(["--session-id", session]);
    }
    args.into_iter().map(str::to_owned).collect()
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
/// it: what the model was given is the three together.
fn spent(message: &Value) -> Option<Spent> {
    let usage = &message["usage"];
    let tokens = |of: &str| usage[of].as_u64().unwrap_or_default();
    let cached = tokens("cacheRead");
    let spent = Spent {
        given: tokens("input") + cached + tokens("cacheWrite"),
        cached,
        written: tokens("output"),
        cost: usage["cost"]["total"].as_f64().unwrap_or_default(),
    };
    (spent != Spent::default()).then_some(spent)
}

impl Link {
    fn send(&self, line: Value) {
        if let Some(pipe) = &self.pipe {
            pipe.send(Line::Json(line));
        }
    }

    /// Whether it could go without anyone missing it.
    fn rests(&self) -> bool {
        self.pipe.is_some()
            && self.turn.is_none()
            && !self.wants_past
            && self.past.is_none()
            && !self.busy
    }

    /// Does the next thing it is to do, if it can now.
    fn go_on(&mut self) {
        if !self.ready || self.setting || self.muted {
            return;
        }
        if std::mem::take(&mut self.wants_past) {
            self.past = Some(Vec::new());
            self.send(json!({ "id": PAST, "type": "get_messages_page", "limit": PAGE }));
        }
        let Some(Message { setup, .. }) = &self.waiting else {
            return;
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
        } else if let (Some(pipe), Some(message)) = (&self.pipe, self.waiting.take()) {
            pipe.send(Line::Prompt {
                id: message.id,
                text: message.text,
                files: message.files,
            });
        }
    }

    fn stop(&mut self, now: Millis) {
        if self.turn.take().is_none() {
            return;
        }
        self.asked.clear();
        (self.local, self.room) = (None, None);
        self.rests_since = now;
        // One that was not sent has nothing to be stopped.
        if self.waiting.take().is_none() {
            self.muted = true;
            self.send(json!({ "id": STOP, "type": "abort" }));
        }
    }

    fn decide(&mut self, request: RequestId, decision: Decision, tell: &mut impl FnMut(Event)) {
        let Some(Asked { id, answer }) = self.asked.remove(&request) else {
            return;
        };
        let Awaited::Approval {
            call,
            once,
            always,
            deny,
        } = answer
        else {
            return;
        };
        if decision == Decision::Deny {
            // It is not made: that it was denied says it all.
            self.calls.remove(&call);
        } else if let Some(called) = self.calls.get_mut(&call) {
            called.begin(tell);
        }
        let value = match decision {
            Decision::AllowOnce => once,
            Decision::AllowAlways => always.unwrap_or(once),
            Decision::Deny => deny,
        };
        self.send(json!({ "type": "extension_ui_response", "id": id, "value": value }));
    }

    /// Takes an answer. The question after it, where a form has one more or
    /// could not take this.
    fn reply(&mut self, request: RequestId, text: &str, numbers: &mut Numbers) -> Option<Question> {
        let Asked { id, answer } = self.asked.remove(&request)?;
        let mut response = json!({ "type": "extension_ui_response", "id": id });
        match answer {
            Awaited::Approval { .. } => return None,
            Awaited::Confirmation => {
                response["confirmed"] = text.trim().eq_ignore_ascii_case("yes").into();
            }
            Awaited::Words => response["value"] = text.into(),
            Awaited::Plan(offered) => {
                let is_one = offered.iter().any(|of| of == text);
                response["value"] = if is_one {
                    text.into()
                } else {
                    offered.last()?.as_str().into()
                };
                self.send(response);
                if !is_one {
                    self.send(json!({ "type": "steer", "message": text }));
                }
                return None;
            }
            Awaited::Form(mut form) => {
                form.answer(text);
                return self.ask(id, form, numbers);
            }
        }
        self.send(response);
        None
    }

    /// Asks what the form of request `id` asks next, or sends the form.
    fn ask(&mut self, id: String, form: Form, numbers: &mut Numbers) -> Option<Question> {
        let Some(asked) = form.asks() else {
            self.send(json!({ "type": "extension_ui_response", "id": id, "data": form.data() }));
            return None;
        };
        let request = RequestId(numbers.next());
        let answer = Awaited::Form(form);
        self.asked.insert(request, Asked { id, answer });
        Some(Question {
            request,
            text: asked.text,
            choices: asked.choices,
            many: asked.many,
        })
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
            "response" => return self.answered(now, said, epoch, numbers, tell),
            commands::TOLD => {
                tell(Event::Slashes(commands::read(&said["commands"])));
                return;
            }
            "session_settled" => {
                self.busy = false;
                self.rests_since = now;
                return;
            }
            "notice" => {
                let says = said["message"].as_str().unwrap_or_default();
                if said["level"] == "error" {
                    self.complaint = Some(says.to_owned());
                }
                log::info!("618code: OMP says: {says}");
                return;
            }
            _ if self.muted => return,
            "agent_start" => {
                self.busy = true;
                if self.turn.is_none() {
                    self.calls.clear();
                    self.turn = Some(Turn::Own);
                    tell(Event::Woke);
                }
                return;
            }
            // What is still said between two turns is of none.
            _ if self.turn.is_none() => return,
            _ => {}
        }
        match kind {
            "prompt_result" => {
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
                    let outcome = last.map_or(TurnOutcome::Finished, outcome);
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
        if self.ends_later(&outcome) {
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
        match id {
            STATE => {
                self.ready = true;
                if let Some(session) = data["sessionId"].as_str() {
                    let session = SharedString::from(session.to_owned());
                    self.setup.session = Some(session.clone());
                    tell(Event::SessionNamed(session));
                }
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
                        self.end(now, TurnOutcome::Failed(why), tell);
                    }
                }
            }
            STOP => self.muted = false,
            ROOM => self.room_told(now, data, tell),
            WHOLE => {
                // What was asked for first will do where there is too much.
                let past = self.past.take().unwrap_or_default();
                let whole = history::branch(data);
                let whole = if whole.is_empty() {
                    past.iter().collect()
                } else {
                    whole
                };
                self.remembered(now, whole, epoch, numbers, tell);
            }
            PAST => {
                let Some(past) = &mut self.past else { return };
                if let Some(why) = failed {
                    self.past = None;
                    tell(Event::Remembered(Err(why)));
                    return;
                }
                past.extend(data["messages"].as_array().cloned().unwrap_or_default());
                if let Some(next) = data["nextCursor"].as_str() {
                    self.send(json!({
                        "id": PAST, "type": "get_messages_page", "limit": PAGE, "cursor": next,
                    }));
                    return;
                }
                // These are what the agent goes on with: before a summary
                // there was more.
                if past
                    .iter()
                    .any(|message| message["role"] == history::SUMMARY)
                {
                    self.send(json!({ "id": WHOLE, "type": "get_entries" }));
                    return;
                }
                let messages = self.past.take().unwrap_or_default();
                self.remembered(now, messages.iter().collect(), epoch, numbers, tell);
            }
            _ => {
                let ours = matches!(&self.turn, Some(Turn::Prompted(prompt)) if prompt == id);
                if !ours {
                    return;
                }
                // A failure is told again as the prompt's result, which then
                // is of no turn.
                if let Some(why) = failed {
                    self.end(now, TurnOutcome::Failed(why), tell);
                } else if data["agentInvoked"] == false {
                    self.answered_itself(now, tell);
                }
            }
        }
        self.go_on();
    }

    fn remembered(
        &mut self,
        now: Millis,
        messages: Vec<&Value>,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let told = history::past(messages, &self.setup.folder, epoch, || numbers.next());
        self.rests_since = now;
        tell(Event::Remembered(Ok(told.past)));
    }

    /// Takes in what it wants of the user.
    fn requested(&mut self, said: &Value, numbers: &mut Numbers, tell: &mut impl FnMut(Event)) {
        let Some(id) = said["id"].as_str().map(str::to_owned) else {
            return;
        };
        let method = said["method"].as_str().unwrap_or_default();
        let options: Vec<&str> = said["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let title = said["title"].as_str().unwrap_or_default();
        let mut choices: Vec<SharedString> = Vec::new();
        let mut text = title.to_owned();
        let answer = match method {
            "cancel" => {
                let of = |asked: &Asked| said["targetId"] == *asked.id;
                let gone = self.asked.iter().find(|(_, asked)| of(asked));
                if let Some(request) = gone.map(|(request, _)| *request) {
                    self.asked.remove(&request);
                    tell(Event::Withdrawn(request));
                }
                return;
            }
            "form" => {
                let form = Form::parse(said["html"].as_str().unwrap_or_default());
                match form.map(|form| self.ask(id.clone(), form, numbers)) {
                    Some(Some(question)) => tell(Event::QuestionAsked(question)),
                    // One that cannot be asked must still be answered.
                    _ => self.send(json!({
                        "type": "extension_ui_response", "id": id, "cancelled": true,
                    })),
                }
                return;
            }
            // A plan, which is no call.
            "select" if said["planFilePath"].is_string() => {
                choices.extend(options.iter().map(|says| (*says).to_owned().into()));
                Awaited::Plan(options.iter().map(|says| (*says).to_owned()).collect())
            }
            "select" if said["approval"] == true && options.len() > 1 => {
                let request = RequestId(numbers.next());
                let words = |at: usize| options[at].to_owned();
                let always = options[1..options.len() - 1].iter();
                let always = always.copied().find(|says| says.ends_with("this session"));
                let mut asked = self.approval(request, said, title);
                asked.always = always.is_some();
                let answer = Awaited::Approval {
                    call: said["toolCallId"].as_str().unwrap_or_default().to_owned(),
                    once: words(0),
                    always: always.map(str::to_owned),
                    deny: words(options.len() - 1),
                };
                self.asked.insert(request, Asked { id, answer });
                tell(Event::ApprovalAsked(asked));
                return;
            }
            "select" => {
                choices.extend(options.iter().map(|says| (*says).to_owned().into()));
                Awaited::Words
            }
            "confirm" => {
                if let Some(message) = said["message"].as_str() {
                    text = format!("{title}\n{message}");
                }
                choices.extend(["Yes".into(), "No".into()]);
                Awaited::Confirmation
            }
            "input" | "editor" => Awaited::Words,
            // How a command of an extension answers.
            "notify" if self.local.is_some() => {
                let says = said["message"].as_str().unwrap_or_default();
                tell(Event::Printed(says.to_owned()));
                return;
            }
            // The rest is to be shown, by an app that has a place for it.
            _ => return,
        };
        let request = RequestId(numbers.next());
        self.asked.insert(request, Asked { id, answer });
        tell(Event::QuestionAsked(Question {
            request,
            text: text.into(),
            choices,
            many: false,
        }));
    }

    /// What is asked to be allowed, under `title`: "Allow tool: bash", then
    /// a line for each thing it is about.
    fn approval(&self, request: RequestId, said: &Value, title: &str) -> ApprovalRequest {
        let of = |id: &str| said[id].as_str().and_then(|id| self.calls.get(id));
        let called = of("toolCallId");
        let mut lines = title.lines();
        let name = lines.next().unwrap_or_default();
        let name = name.strip_prefix("Allow tool: ").unwrap_or(name);
        let mut reason = "";
        let mut about = Vec::new();
        for line in lines {
            match line.strip_prefix("Reason: ") {
                Some(says) => reason = says,
                None => about.push(line),
            }
        }
        if name == "task" && reason.is_empty() {
            // OMP gives them full access, whatever the thread has.
            reason = "Subagents then work without asking you.";
        }
        let command = about
            .first()
            .and_then(|line| line.strip_prefix("Command: "));
        let tool = match (called, command) {
            (Some(called), _) => called.tool.clone(),
            // A call from inside of another has no row of its own.
            (None, Some(first)) => Tool::Command {
                line: [&[first], &about[1..]].concat().join("\n").into(),
            },
            (None, None) => Tool::Other {
                name: name.to_owned().into(),
                about: about.join("\n").into(),
            },
        };
        ApprovalRequest {
            request,
            call: called.map(|called| called.call),
            tool,
            reason: reason.to_owned().into(),
            always: false,
        }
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
