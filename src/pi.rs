//! Pi behind the boundary to the agents ([`crate::agent`]): the threads'
//! processes, what each is told, and what it says as [`Event`]s.
//!
//! A thread has a process, `pi --mode rpc`, from when it is first looked at or
//! written to, and gives it up once it rested for [`RESTS`]. The conversation
//! is Pi's to keep. The app knows it by the session's id, and a later process
//! goes on with it.
//!
//! Pi never asks before it uses a tool, so all there is to set is the model
//! and the effort, which it takes while it runs.
//!
//! # When a turn is over
//!
//! `agent_settled` ends one: an `agent_end` before it may be followed by
//! another try, or by a summary of the conversation. A command of an extension
//! ends as Pi answers it, unless it had a run begin, which is told only after
//! that answer: so it is asked for once more before the turn ends.
//!
//! # Stopping
//!
//! Pi passes over an `abort` that comes before it took the message in, and
//! goes on with that. One that was not answered yet is stopped once more as
//! it is.

mod answers;
mod asking;
pub(crate) mod commands;
mod history;
pub(crate) mod offers;
#[cfg(test)]
mod tests;
mod tools;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use self::asking::Asked;
use crate::agent::{
    Ability, Agent, CallId, Command, Effort, Event, MadeRoom, Millis, Order, Permission, Report,
    RequestId, Spent, ThreadId, Tool, TurnOutcome, TurnSetup, command_in,
};
use crate::agents::{Facts, Heard, Numbers};
use crate::omp::process::{Ends, Frame, Line, Pipe, Program, Programs};

pub(crate) const FACTS: Facts = Facts {
    name: "Pi",
    abilities: &[Ability::Steer, Ability::Commands, Ability::Compact],
    permissions: &[Permission::Full],
    no_others: "Pi never asks before it uses a tool, so it always has full access.",
    refused: commands::REFUSED,
};

pub(crate) static PROGRAM: Program = Program {
    name: "Pi",
    file: "pi",
    named_by: "PI_BIN",
    homes: &[".local/bin/pi", ".pi/agent/bin/pi", ".bun/bin/pi"],
    found: OnceLock::new(),
};

/// How long a process stays with nothing to do.
const RESTS: Millis = 10 * 60_000;

// The commands whose answers matter, by their ids.
const STATE: &str = "state";
const COMMANDS: &str = "commands";
const MODEL: &str = "model";
const EFFORT: &str = "effort";
const PAST: &str = "past";
const STOP: &str = "stop";
/// After the id of a prompt: whether the command it was had a run begin.
const HANDLED: &str = "-handled";

pub(crate) struct Pi {
    programs: Arc<dyn Programs>,
    /// Takes what the processes say to whoever gives it to [`Pi::take`].
    heard: UnboundedSender<Heard>,
    links: BTreeMap<ThreadId, Link>,
    /// When the app started, in milliseconds of the system's clock.
    epoch: Millis,
    numbers: Numbers,
}

/// The process of a thread.
struct Link {
    run: u32,
    pipe: Box<dyn Pipe>,
    folder: SharedString,
    /// What it runs with. The effort is not known after another model was
    /// set, which may have changed it.
    model: SharedString,
    effort: Option<Effort>,
    /// It told of its state: it can be told what to do.
    ready: bool,
    /// What it is to run with is on its way to it.
    setting: bool,
    /// The message that is to be sent once all that is settled.
    waiting: Option<Message>,
    /// The id of the prompt it has not answered yet.
    sent: Option<String>,
    /// How many stops it has not answered: until then, what it says is of the
    /// turn they ended.
    stops: u32,
    /// The prompt that was sent is of a stopped turn, and may yet begin.
    late: bool,
    /// It works on something, whoever began that.
    runs: bool,
    turn: Option<Turn>,
    /// It is to be asked for the past, or was.
    wants_past: bool,
    reads_past: bool,
    /// What it wrote of a message or a thought, while that is only blanks.
    blank: Option<String>,
    /// The tools it called in this turn, by the ids it gave them.
    calls: HashMap<String, Called>,
    asked: HashMap<RequestId, Asked>,
    /// The commands its extensions carry out, without a run of its own.
    of_extensions: HashSet<String>,
    /// Since when it has nothing to do.
    rests_since: Millis,
}

struct Message {
    id: String,
    text: String,
    files: Vec<String>,
    model: SharedString,
    effort: Effort,
}

struct Turn {
    /// The id of the prompt it is of; none where Pi began it by itself.
    prompt: Option<String>,
    /// The command that prompt was, as it was typed.
    typed: Option<String>,
    /// It is known what the model got of the user's.
    given: bool,
    /// How it ends, by the last message.
    outcome: TurnOutcome,
}

/// A call that was begun.
struct Called {
    call: CallId,
    name: String,
    tool: Tool,
    args: Value,
    output: String,
}

impl Pi {
    pub(crate) fn new(
        programs: Arc<dyn Programs>,
        heard: UnboundedSender<Heard>,
        epoch: Millis,
    ) -> Self {
        Self {
            programs,
            heard,
            links: BTreeMap::new(),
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
                        link.turn = Some(Turn {
                            prompt: Some(id.clone()),
                            typed: text.starts_with('/').then(|| text.to_string()),
                            given: false,
                            outcome: TurnOutcome::Finished,
                        });
                        link.waiting = Some(Message {
                            id,
                            text: text.to_string(),
                            files: files.iter().map(ToString::to_string).collect(),
                            model: setup.model,
                            effort: setup.effort,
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
            Command::Reply { request, text } => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.reply(request, &text);
                }
            }
            // It asks for no permission, and hands no work to others.
            Command::Decide { .. } | Command::Subagent { .. } => {}
            Command::Leave => {
                if let Some(mut link) = self.links.remove(&thread) {
                    link.stop(now);
                }
            }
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
        let mut tell = |event| {
            reports.push(Report {
                thread,
                at: now,
                event,
            });
        };
        match frame {
            Frame::Said(said) => {
                link.said(now, &said, self.epoch, &mut self.numbers, &mut tell);
            }
            Frame::Gone(complaint) => {
                let link = self.links.remove(&thread).expect("it was there");
                // What it warned of as it began is not why.
                let why = if complaint.starts_with("Warning:") {
                    "Pi stopped.".into()
                } else {
                    SharedString::from(complaint)
                };
                if link.wants_past || link.reads_past {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if link.turn.is_some() {
                    tell(Event::TurnEnded(TurnOutcome::Failed(why)));
                }
            }
        }
    }

    /// Lets go of the processes that rested for long enough, and of the
    /// questions that no longer wait. To be called now and then.
    pub(crate) fn tidy(&mut self, now: Millis, reports: &mut Vec<Report>) {
        for (&thread, link) in &mut self.links {
            for request in link.withdrawn(now) {
                reports.push(Report {
                    thread,
                    at: now,
                    event: Event::Withdrawn(request),
                });
            }
        }
        self.links
            .retain(|_, link| !link.rests() || now - link.rests_since < RESTS);
    }

    /// The process of the thread, the one it has or a new one.
    fn link(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: &TurnSetup,
    ) -> Result<&mut Link, String> {
        if !self.links.contains_key(&thread) {
            let link = self.start(now, thread, setup)?;
            self.links.insert(thread, link);
        }
        Ok(self.links.get_mut(&thread).expect("it has one now"))
    }

    fn start(&mut self, now: Millis, thread: ThreadId, setup: &TurnSetup) -> Result<Link, String> {
        let run = self.numbers.next();
        let heard = self.heard.clone();
        let pipe = self.programs.start(
            &setup.folder,
            &launch(setup),
            &[],
            Ends::ByItself,
            Box::new(move |frame| {
                // Nobody listens any more as the app closes.
                let _ = heard.send(Heard {
                    agent: Agent::Pi,
                    thread,
                    run,
                    frame,
                });
            }),
        )?;
        for line in [
            json!({ "id": STATE, "type": "get_state" }),
            json!({ "id": COMMANDS, "type": "get_commands" }),
        ] {
            pipe.send(Line::Json(line));
        }
        Ok(Link {
            run,
            pipe,
            folder: setup.folder.clone(),
            model: setup.model.clone(),
            effort: Some(setup.effort),
            ready: false,
            setting: false,
            waiting: None,
            sent: None,
            stops: 0,
            late: false,
            runs: false,
            turn: None,
            wants_past: false,
            reads_past: false,
            blank: Some(String::new()),
            calls: HashMap::new(),
            asked: HashMap::new(),
            of_extensions: HashSet::new(),
            rests_since: now,
        })
    }
}

/// What a process is started with. A session it does not know yet is begun
/// under that id.
fn launch(setup: &TurnSetup) -> Vec<String> {
    let mut args = vec!["--mode", "rpc"];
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
            TurnOutcome::Failed(plain(why.unwrap_or("The model failed.")).into())
        }
        // A call that nothing came after: Pi was gone by then.
        Some("aborted" | "toolUse") => TurnOutcome::Stopped,
        _ => TurnOutcome::Finished,
    }
}

/// What requests took, by the `usage` Pi has of them, where it has one. Its
/// `input` is only what was neither read from the cache nor written to it:
/// what the model was given is the three together.
fn spent(usage: &Value) -> Option<Spent> {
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

/// What the request took that an agent's `message` answers. Of one that was
/// cut off Pi has only what it began with, and nothing is told of it as that
/// happens: it is left out.
fn spent_on(message: &Value) -> Option<Spent> {
    let whole = message["stopReason"] != "aborted";
    whole.then(|| spent(&message["usage"]))?
}

/// That the conversation was summed up. How much room there is since is only
/// told as it happens, and only guessed: a past does not have it.
fn made_room(summed_up: &Value) -> Option<Event> {
    Some(Event::MadeRoom(MadeRoom {
        before: summed_up["tokensBefore"].as_u64().unwrap_or_default() as u32,
        after: None,
        summary: summed_up["summary"].as_str()?.to_owned().into(),
    }))
}

/// Why something failed, in a line. What a provider sent is told by the
/// message in it, and the way out by where it is: Pi's own commands are only
/// there in its terminal.
fn plain(why: &str) -> String {
    let first = why.trim().lines().next().unwrap_or_default();
    if why.contains("/login") {
        return format!("{first} Log in with pi in a terminal.");
    }
    let sent = why.split_once('{').and_then(|(before, _)| {
        let body: Value = serde_json::from_str(&why[before.len()..]).ok()?;
        let says = body["message"]
            .as_str()
            .or(body["error"]["message"].as_str())?;
        Some(format!("{before}{says}"))
    });
    sent.unwrap_or_else(|| first.to_owned())
}

impl Link {
    fn send(&self, line: Value) {
        self.pipe.send(Line::Json(line));
    }

    /// What it says now is of a turn that was stopped.
    fn is_muted(&self) -> bool {
        self.stops > 0 || self.late
    }

    /// Whether it could go without anyone missing it.
    fn rests(&self) -> bool {
        self.turn.is_none()
            && !self.wants_past
            && !self.reads_past
            && !self.runs
            && !self.is_muted()
    }

    /// Does the next thing it is to do, if it can now.
    fn go_on(&mut self) {
        if !self.ready || self.setting || self.is_muted() {
            return;
        }
        if std::mem::take(&mut self.wants_past) {
            self.reads_past = true;
            self.send(json!({ "id": PAST, "type": "get_entries" }));
        }
        let Some(message) = self.waiting.take() else {
            return;
        };
        // With no model named it runs Pi's own.
        if !message.model.is_empty() && message.model != self.model {
            let (provider, id) = message
                .model
                .split_once('/')
                .unwrap_or(("", &message.model));
            self.send(json!({
                "id": MODEL, "type": "set_model", "provider": provider, "modelId": id,
            }));
            self.model = message.model.clone();
            self.effort = None;
            self.setting = true;
            self.waiting = Some(message);
        } else if !message.model.is_empty() && self.effort != Some(message.effort) {
            self.send(json!({
                "id": EFFORT, "type": "set_thinking_level", "level": message.effort.slug(),
            }));
            self.effort = Some(message.effort);
            self.setting = true;
            self.waiting = Some(message);
        } else if let Some(command) = commands::compact(&message.id, &message.text) {
            self.send(command);
        } else {
            self.sent = Some(message.id.clone());
            self.pipe.send(Line::Prompt {
                id: message.id,
                text: message.text,
                files: message.files,
            });
        }
    }

    fn stop(&mut self, now: Millis) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.cancel_all();
        self.rests_since = now;
        // One that was not sent has nothing to be stopped.
        if self.waiting.take().is_some() {
            return;
        }
        self.abort();
        if self.sent.is_some() {
            // A command of an extension may never be answered, and keeps Pi
            // from nothing.
            let typed = turn.typed.unwrap_or_default();
            if self.of_extensions.contains(command_in(&typed).0) {
                self.sent = None;
            } else {
                self.late = true;
            }
        }
    }

    fn abort(&mut self) {
        self.stops += 1;
        self.send(json!({ "id": STOP, "type": "abort" }));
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
            "extension_ui_request" => return self.requested(now, said, numbers, tell),
            "extension_error" => {
                log::warn!("618code: an extension of Pi failed: {}", said["error"]);
                return;
            }
            "agent_start" => self.runs = true,
            "agent_settled" => {
                self.runs = false;
                self.rests_since = now;
            }
            _ => {}
        }
        if self.is_muted() {
            return;
        }
        if kind == "agent_start" && self.turn.is_none() {
            self.calls.clear();
            self.turn = Some(Turn {
                prompt: None,
                typed: None,
                given: false,
                outcome: TurnOutcome::Finished,
            });
            tell(Event::Woke);
        }
        // What is still said between two turns is of none.
        let Some(turn) = &mut self.turn else { return };
        match kind {
            "agent_settled" => {
                let outcome = if said["aborted"] == true {
                    TurnOutcome::Stopped
                } else {
                    turn.outcome.clone()
                };
                // The command that had it begin may still go on.
                if self.sent.is_none() {
                    self.end(now, outcome, tell);
                }
            }
            "message_update" => self.writes(&said["assistantMessageEvent"], tell),
            "message_end" => {
                let message = &said["message"];
                match message["role"].as_str() {
                    Some("user") => {
                        if !std::mem::replace(&mut turn.given, true)
                            && let Some(typed) = &turn.typed
                            && let Some(at) = message["timestamp"].as_i64()
                            && tools::said(&message["content"]) != *typed
                        {
                            tell(Event::Reworded { at: at - epoch });
                        }
                    }
                    Some("assistant") => {
                        turn.outcome = outcome(message);
                        self.blank = Some(String::new());
                        tell(Event::TextEnded);
                        let used = message["usage"]["totalTokens"].as_u64();
                        if let Some(used @ 1..) = used {
                            tell(Event::ContextChanged { used: used as u32 });
                        }
                        if let Some(spent) = spent_on(message) {
                            tell(Event::Spent(spent));
                        }
                    }
                    _ => {}
                }
            }
            "tool_execution_start" | "tool_execution_update" | "tool_execution_end" => {
                self.called(kind, said, numbers, tell);
            }
            "auto_retry_start" | "summarization_retry_scheduled" => {
                let why = plain(said["errorMessage"].as_str().unwrap_or("the model failed"));
                tell(Event::Doing(format!("Trying again: {why}").into()));
            }
            "compaction_start" => tell(Event::Doing("Summarizing the conversation".into())),
            "compaction_end" => {
                let result = &said["result"];
                let Some(made) = made_room(result) else {
                    tell(Event::Doing("Working".into()));
                    return;
                };
                tell(made);
                if let Some(used) = result["estimatedTokensAfter"].as_u64() {
                    tell(Event::ContextChanged { used: used as u32 });
                }
                if let Some(spent) = spent(&result["usage"]) {
                    tell(Event::Spent(spent));
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, now: Millis, outcome: TurnOutcome, tell: &mut impl FnMut(Event)) {
        self.turn = None;
        self.cancel_all();
        self.rests_since = now;
        tell(Event::TurnEnded(outcome));
    }

    /// Takes in more of the message it writes. One of nothing but blanks,
    /// which some models begin with before they call a tool, is none.
    fn writes(&mut self, event: &Value, tell: &mut impl FnMut(Event)) {
        let kind = event["type"].as_str().unwrap_or_default();
        match kind {
            "thinking_delta" | "text_delta" => {
                let mut chunk = event["delta"].as_str().unwrap_or_default().to_owned();
                if let Some(blank) = &mut self.blank {
                    blank.push_str(&chunk);
                    if blank.trim().is_empty() {
                        return;
                    }
                    chunk = std::mem::take(blank);
                    self.blank = None;
                }
                tell(if kind == "text_delta" {
                    Event::TextChunk(chunk)
                } else {
                    Event::ThinkingChunk(chunk)
                });
            }
            "thinking_end" | "text_end" => {
                self.blank = Some(String::new());
                tell(Event::TextEnded);
            }
            _ => {}
        }
    }

    /// Takes in what a tool does.
    fn called(
        &mut self,
        kind: &str,
        said: &Value,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let id = said["toolCallId"].as_str().unwrap_or_default();
        if kind == "tool_execution_start" {
            let args = said["args"].clone();
            let name = said["toolName"].as_str().unwrap_or_default();
            let tool = tools::begun(name, &args, &self.folder);
            let call = CallId(numbers.next());
            let called = Called {
                call,
                name: name.to_owned(),
                tool: tool.clone(),
                args,
                output: String::new(),
            };
            self.calls.insert(id.to_owned(), called);
            tell(Event::ToolStarted { call, tool });
            return;
        }
        let Some(called) = self.calls.get_mut(id) else {
            return;
        };
        let call = called.call;
        let ended = kind == "tool_execution_end";
        let result = &said[if ended { "result" } else { "partialResult" }];
        let output = tools::output(result);
        if output != called.output {
            called.output.clone_from(&output);
            tell(Event::ToolOutput { call, output });
        }
        if ended {
            let succeeded = said["isError"] != true;
            let known = tools::known(&called.name, &called.tool, &called.args, result);
            if let Some(tool) = known.filter(|_| succeeded) {
                tell(Event::ToolChanged { call, tool });
            }
            tell(Event::ToolEnded { call, succeeded });
        }
    }
}
