//! Pi behind the boundary to the agents ([`crate::agent`]): the threads'
//! processes, what each is told, and what it says as [`Event`]s.
//!
//! A thread has a process, `pi --mode rpc`, from when something is first typed
//! to it or asked of it, and gives it up once it rested for [`RESTS`]. The
//! conversation is Pi's to keep. The app knows it by the session's id, and a
//! later process goes on with it.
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
//! it is. A command of an extension is not stopped by that, and may ask for
//! something much later: nobody is asked for a stopped one ([`Link::left`]).

mod answers;
mod asking;
pub(crate) mod commands;
mod history;
mod messages;
pub(crate) mod offers;
pub(crate) mod sessions;
mod steering;
#[cfg(test)]
mod tests;
mod told;
mod tools;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use self::asking::Asked;
use self::messages::{asked, made_room, outcome, plain, spent, spent_on};
use self::steering::Steering;
use crate::agent::{
    Ability, Agent, CallId, Command, Effort, Event, Millis, Order, Past, Permission, Report,
    RequestId, Spent, ThreadId, Tool, TurnOutcome, TurnSetup, command_in,
};
use crate::agents::{Facts, Heard, Numbers};
use crate::instance;
use crate::omp::process::{Ends, Frame, Line, Pipe, Program, Programs, let_go};

pub(crate) const FACTS: Facts = Facts {
    name: "Pi",
    abilities: &[Ability::Steer, Ability::Commands, Ability::Compact],
    permissions: &[Permission::Full],
    no_others: "Pi never asks before it uses a tool, so it always has full access.",
    refused: commands::REFUSED,
};

pub(crate) static PROGRAM: Program = Program {
    name: "Pi",
    page: "pi.dev",
    file: "pi",
    named_by: "PI_BIN",
    homes: &[
        ".local/bin/pi",
        ".pi/agent/bin/pi",
        ".bun/bin/pi",
        // Where npm puts what it installs for all of Windows.
        "AppData/Roaming/npm/pi",
    ],
    sessions: sessions::folder,
    // Over RPC it passes over all that a project brings, unless the user said
    // otherwise in Pi itself (1.10.0).
    loads_code: false,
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
    /// The session it is in, which the app is told of once Pi keeps something
    /// in it: until then the thread is not bound to Pi, nor to its folder.
    session: SharedString,
    begun: bool,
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
    /// The prompts of stopped turns that it has not answered, each a command
    /// of an extension: it may still go on.
    left: HashSet<String>,
    /// It works on something, whoever began that.
    runs: bool,
    turn: Option<Turn>,
    /// What was sent for that turn while it runs.
    steering: Steering,
    /// It is to be asked for the past, or was.
    wants_past: bool,
    reads_past: bool,
    /// What it wrote of a message or a thought, while that is only blanks.
    blank: Option<String>,
    /// What it spent since the last turn: it is of the next one.
    owed: Spent,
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
    /// What that prompt says, as it was typed.
    typed: String,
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

    /// The system's clock was set anew: the app started at `epoch` by it.
    pub(crate) fn clock_set(&mut self, epoch: Millis) {
        self.epoch = epoch;
    }

    /// Whether the thread has a process.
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
        answers::titled(&kept["title"], tell);
        history::past(kept, folder, self.epoch, || self.numbers.next())
    }

    /// The thread is to have a process for what comes next. The one it has is kept
    /// for as long again.
    fn ready(&mut self, now: Millis, thread: ThreadId, setup: &TurnSetup) {
        match self.link(now, thread, setup) {
            Ok(link) => link.rests_since = now,
            Err(why) => log::info!("618code: Pi is not there before a message: {why}"),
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
            Command::Ready(setup) => self.ready(now, thread, &setup),
            Command::Prompt { text, files, setup } => {
                let id = format!("prompt-{}", self.numbers.next());
                match self.link(now, thread, &setup) {
                    Ok(link) => {
                        link.calls.clear();
                        link.leaves_steers();
                        link.turn = Some(Turn {
                            prompt: Some(id.clone()),
                            typed: text.to_string(),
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
                    let files = files.iter().map(ToString::to_string).collect();
                    let numbers = &mut self.numbers;
                    link.steer(message, text.to_string(), files, numbers, &mut tell);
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
            Command::Reply { request, text } => {
                if let Some(link) = self.links.get_mut(&thread) {
                    link.reply(request, &text);
                }
            }
            // It asks for no permission, hands no work to others, only knows the
            // sum of its context, writes no titles and answers nothing on the side.
            Command::Decide { .. }
            | Command::Subagent { .. }
            | Command::TellContext(_)
            | Command::Title
            // It has one permission.
            | Command::Permit(_)
            // What a folder brings is asked of OMP only.
            | Command::Trust(_)
            | Command::Side(_) => {}
            Command::Leave => {
                if let Some(mut link) = self.links.remove(&thread) {
                    link.stop(now, &mut tell);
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
                let_go(said);
            }
            Frame::Gone(complaint) => {
                let mut link = self.links.remove(&thread).expect("it was there");
                let why = SharedString::from(plain(&complaint));
                if link.wants_past || link.reads_past {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if link.turn.is_some() {
                    if link.waiting.is_some() || (link.sent.is_some() && !link.runs) {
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

    /// The app ends.
    pub(crate) fn quits(&self) {
        for link in self.links.values() {
            link.quits();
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
            &[launch(setup), told::args(Path::new(setup.folder.as_str()))].concat(),
            &instance::mark(thread),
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
            // It is given none where the model is Pi's own.
            effort: (!setup.model.is_empty()).then_some(setup.effort),
            ready: false,
            session: SharedString::default(),
            begun: setup.session.is_some(),
            setting: false,
            waiting: None,
            sent: None,
            stops: 0,
            late: false,
            left: HashSet::new(),
            runs: false,
            turn: None,
            steering: Steering::default(),
            wants_past: false,
            reads_past: false,
            blank: Some(String::new()),
            owed: Spent::default(),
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

impl Link {
    fn send(&self, line: Value) {
        self.pipe.send(Line::Json(line));
    }

    /// What it says now is of a turn that was stopped.
    fn is_muted(&self) -> bool {
        (self.stops > 0 && !self.steering.stopping) || self.late
    }

    /// A command of an extension may ask and tell something now: that of the
    /// turn under way, and none that was stopped.
    fn asks(&self) -> bool {
        self.turn.is_some() && !self.is_muted() && self.left.is_empty()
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
            return self.send_steers();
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
                steers: false,
            });
            self.send_steers();
        }
    }

    fn stop(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        let again = self.steering.stopping;
        if again {
            // Once more: it ends without waiting for Pi to say so.
            self.leaves_steers();
        } else if self.stops_later() {
            return;
        }
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.cancel_all();
        self.rests_since = now;
        if self.gives_up(tell) {
            tell(Event::TurnEnded(TurnOutcome::Stopped));
        }
        // One that was not sent has nothing to be stopped.
        if self.waiting.take().is_some() {
            return;
        }
        if !again {
            self.abort();
        }
        if let Some(sent) = self.sent.take() {
            // A command of an extension may never be answered, and keeps Pi
            // from nothing.
            if self.of_extensions.contains(command_in(&turn.typed).0) {
                self.left.insert(sent);
            } else {
                self.sent = Some(sent);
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
                let why = said["error"].as_str().unwrap_or_default();
                log::warn!("618code: an extension of Pi failed: {why}");
                // Its command says nothing else of that.
                if said["event"] == "command"
                    && self.asks()
                    && let Some(turn) = &mut self.turn
                {
                    turn.outcome = TurnOutcome::Failed(plain(why).into());
                }
                return;
            }
            "entry_appended" if said["entry"]["type"] == "usage" => {
                if let Some(spent) = spent(&said["entry"]["usage"]) {
                    self.owed += spent;
                }
            }
            "agent_start" => {
                self.runs = true;
                if !std::mem::replace(&mut self.begun, true) {
                    tell(Event::SessionNamed(self.session.clone()));
                }
            }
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
                typed: String::new(),
                given: false,
                outcome: TurnOutcome::Finished,
            });
            tell(Event::Woke);
        }
        // What is still said between two turns is of none.
        let Some(turn) = &mut self.turn else { return };
        if self.owed != Spent::default() {
            tell(Event::Spent(std::mem::take(&mut self.owed)));
        }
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
                    Some("user") if turn.given || turn.prompt.is_none() => {
                        self.steered(message, epoch, tell);
                    }
                    Some("user") => {
                        let given = asked(&message["content"]);
                        // The names of files go under what was typed.
                        let same = given.strip_prefix(&turn.typed).is_some_and(|more| {
                            more.is_empty() || more.trim_start().starts_with("Attached files:")
                        });
                        turn.given = true;
                        if !same && let Some(at) = message["timestamp"].as_i64() {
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
                    // A tool may ask a model too.
                    Some("toolResult") => {
                        if let Some(spent) = spent(&message["usage"]) {
                            tell(Event::Spent(spent));
                        }
                    }
                    _ => {}
                }
            }
            // The stop is not what came of it.
            "tool_execution_end" if self.steering.stopping && said["isError"] == true => {}
            // What a script calls is told by what the script prints: a past
            // does not have what came of each.
            "tool_execution_start" | "tool_execution_update" | "tool_execution_end"
                if said["parentToolCallId"].is_null() =>
            {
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
        if self.ends_after_steers(&outcome, tell) {
            return;
        }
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
