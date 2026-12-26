//! What the tests run the app on: a few projects with threads in every
//! state one can be in, and a stand-in for OMP that says what a test has it
//! say.

pub(crate) mod replay;

use std::any::Any;
use std::collections::BTreeMap;
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use nsh_base::TerminalSize;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::Computer;
use crate::agent::{
    Agent, ApprovalRequest, CallId, Change, Decision, DiffLine, Effort, Event, FileDiff, Limits,
    Millis, Offered, Permission, Question, RequestId, ThreadId, Tool, TurnOutcome, Usage,
    UsageWindow,
};
use crate::agents::Reached;
use crate::awake::Awake;
use crate::editors::{Editor, Editors};
use crate::instance::Calls;
use crate::ledger::Places;
use crate::model::Model;
use crate::model::catalog::{Asked, Catalog, Offers};
use crate::model::phones;
use crate::model::projects::{Project, ProjectId};
use crate::model::saved::Work;
use crate::model::settings::{Profile, ProfileId, Settings};
use crate::model::thread::{Desk, Draft, Setup, Thread};
use crate::model::voice::engines::{self, Ready};
use crate::model::windows::SavedLayout;
use crate::omp::process::{Ended, Ends, Frame, Heard, Line, Pipe, Programs, Ran};
use crate::omp::sound;
use crate::remote::docs;
use crate::remote::link::{self, Carrier, computer};
use crate::remote::pairing::{Computer as Paired, Key, Place};
use crate::remote::wire::ToPhone;
use crate::store::Store;
use crate::terminals::{Foreground, Output, Shell, Shells};
use crate::{shell, storage};

const MINUTE: Millis = 60_000;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;

/// What the main window shows when nothing else is asked for.
const LAYOUT: &str = r#"{"windows":[{"id":0,"layout":"h(t(thread-1*,thread-2,agents))",
    "focus":"thread-1","sidebar":{"shown":true,"share":0.18}}]}"#;

/// The model of the test world, as it is when nothing is kept.
pub(crate) fn world() -> Model {
    restored(None)
}

/// The same, with the windows of `layout`.
pub(crate) fn restored(layout: Option<&SavedLayout>) -> Model {
    model(Settings::default(), layout)
}

fn model(mut settings: Settings, layout: Option<&SavedLayout>) -> Model {
    let profile = |(id, (name, model)): (u32, (&'static str, &'static str))| Profile {
        id: ProfileId(id),
        name: name.into(),
        agent: Agent::Omp,
        model: model.into(),
        effort: Effort::Medium,
        permission: Permission::Ask,
        limits: Limits::default(),
    };
    let names = [("Claude", "anthropic/opus"), ("Google", "google/flash")];
    settings.profiles = (0..).zip(names).map(profile).collect();

    let first: SavedLayout = serde_json::from_str(LAYOUT).unwrap();
    // The threads have to be there for their tabs to be.
    let mut work = Work::default();
    work.stand_in(1..=12);
    let mut model = Model::new(settings, &work, 0, Some(layout.unwrap_or(&first)));
    model.projects = ["harbor", "618player", "lattice", "fieldnotes"]
        .into_iter()
        .zip(0..)
        .map(|(name, id)| Project::new(ProjectId(id), format!("/nowhere/{name}")))
        .collect();
    model.threads = CAST
        .iter()
        .zip(1..)
        .map(|(cast, id)| (ThreadId(id), cast.thread(ThreadId(id), &model.settings)))
        .collect();
    model.recent = model.threads.keys().copied().collect();
    let changed_at = |id: &ThreadId| std::cmp::Reverse(model.threads[id].changed_at);
    model.recent.sort_by_key(changed_at);
    *model.offers.of_mut(Agent::Omp) = Offers {
        catalog: catalog(),
        asked: Asked::Told,
    };
    model.offers.usage = usage();
    engines::stand_in(&mut model, Ready::Yes);
    model.take_touched();
    model.look_at_focused();
    // Those that run began before the test did.
    model.follow_turns(0);
    model.has_no_news();
    model
}

fn catalog() -> Catalog {
    use Effort::{High, Low, Medium, Off};
    let offered = |selector: &'static str, name: &'static str, provider: &'static str| Offered {
        selector: selector.into(),
        name: name.into(),
        provider: provider.into(),
        context: 200_000,
        efforts: vec![Off, Low, Medium, High],
    };
    Catalog {
        models: vec![
            offered("anthropic/opus", "Opus", "Anthropic"),
            offered("anthropic/sonnet", "Sonnet", "Anthropic"),
            offered("google/flash", "Gemini Flash", "Google"),
        ],
        default: Some(("anthropic/opus".into(), Medium)),
        small: Some(("google/flash".into(), "commit")),
        version: "1.0.0".into(),
        program: "/usr/bin/omp".into(),
    }
}

fn usage() -> Vec<Usage> {
    let window = |label: &'static str, used, resets_in| UsageWindow {
        label: label.into(),
        lasts: label.to_lowercase().into(),
        models: Vec::new(),
        used,
        resets_at: Some(resets_in),
        length: None,
    };
    vec![
        Usage {
            provider: "Anthropic".into(),
            windows: vec![
                window("5 hours", 0.62, HOUR + 48 * MINUTE),
                window("Week", 0.34, 4 * DAY),
            ],
        },
        Usage {
            provider: "OpenAI".into(),
            windows: vec![window("5 hours", 0.87, 41 * MINUTE)],
        },
    ]
}

/// How a thread is found.
#[derive(Clone, Copy, PartialEq)]
enum State {
    /// At rest, and read.
    Read,
    /// Finished, and not looked at yet.
    Unread,
    Running,
    AsksToRun,
    AsksWhich,
    Failed,
}

struct Cast {
    title: &'static str,
    project: u32,
    /// The turns that finished before the last one.
    earlier: usize,
    state: State,
    /// How long ago it last did something.
    ago: Millis,
    draft: &'static str,
}

const fn cast(title: &'static str, project: u32, state: State, ago: Millis) -> Cast {
    Cast {
        title,
        project,
        earlier: 1,
        state,
        ago,
        draft: "",
    }
}

const CAST: [Cast; 12] = [
    cast("Fix login", 0, State::Running, 0),
    cast("Gapless playback of Opus", 1, State::AsksToRun, 3 * MINUTE),
    cast("Chart axis", 2, State::Unread, 11 * MINUTE),
    cast(
        "Rate limit the token endpoint",
        0,
        State::AsksWhich,
        6 * MINUTE,
    ),
    cast(
        "Cover art blinks during a scan",
        1,
        State::Unread,
        34 * MINUTE,
    ),
    cast("Crosshair picks the wrong candle", 2, State::Running, 0),
    Cast {
        draft: "Try it again, but ",
        ..cast("Move sessions to Redis", 0, State::Failed, 2 * HOUR)
    },
    Cast {
        earlier: 60,
        ..cast("Flaky checkout test", 0, State::Read, 5 * HOUR)
    },
    cast("Merge notes edited offline", 3, State::Running, 0),
    cast("Split the renderer", 2, State::Read, 26 * HOUR),
    cast("How does the audio thread work?", 1, State::Read, 2 * DAY),
    cast("Release notes for 2.4", 3, State::Read, 3 * DAY),
];

/// What a thread that finished ends with.
const ANSWER: &str = "The labels fall on round values and no longer touch.\n\n```rust\n\
    fn round_step(rough: f64) -> f64 {\n    rough.ceil()\n}\n```\n\nThat is all.";

impl Cast {
    fn thread(&self, id: ThreadId, settings: &Settings) -> Thread {
        let desk = Desk {
            draft: Draft {
                text: self.draft.to_owned(),
                ..Draft::default()
            },
            setup: Setup::of(&settings.profiles[0]),
            project: ProjectId(self.project),
        };
        let mut thread = Thread::new(id, desk, 0);
        let mut number = id.0 * 1_000;
        let mut at = -self.ago - (self.earlier as Millis + 1) * MINUTE;
        for _ in 0..self.earlier {
            thread.prompted(at, self.title.into(), Vec::new());
            look_around(&mut thread, at, &mut number);
            thread.apply(at, Event::TurnEnded(TurnOutcome::Finished));
            at += MINUTE;
        }
        thread.title = self.title.into();
        thread.title_written = true;
        thread.prompted(at, self.title.into(), Vec::new());
        look_around(&mut thread, at, &mut number);
        at = -self.ago;
        let request = RequestId(number + 1);
        let ending = match self.state {
            State::Read | State::Unread => {
                for path in ["src/axis/linear.rs", "src/axis/time.rs"] {
                    number += 1;
                    call(&mut thread, at, number, Tool::Edit([diff(path)].into()), "");
                }
                thread.apply(at, Event::TextChunk(ANSWER.to_owned()));
                Event::TurnEnded(TurnOutcome::Finished)
            }
            State::Running => Event::TextEnded,
            State::AsksToRun => Event::ApprovalAsked(ApprovalRequest {
                request,
                call: None,
                tool: Tool::Command {
                    line: "cargo test audio::decoder".into(),
                },
                reason: "Runs the tests of the decoder.".into(),
                always: true,
            }),
            State::AsksWhich => Event::QuestionAsked(Question {
                request,
                text: "What should a client over the limit get?".into(),
                choices: ["Error at once", "Wait up to a second"]
                    .map(SharedString::from)
                    .into(),
                many: false,
            }),
            State::Failed => Event::TurnEnded(TurnOutcome::Failed(
                "The provider is overloaded. Try again in a moment.".into(),
            )),
        };
        thread.apply(at, ending);
        if self.state == State::Read {
            thread.seen();
        }
        thread
    }
}

/// How every turn begins.
fn look_around(thread: &mut Thread, at: Millis, number: &mut u32) {
    thread.apply(at, Event::ThinkingChunk("It goes through a route.".into()));
    thread.apply(at, Event::TextChunk("I will look at it first.".into()));
    *number += 1;
    let read = Tool::Read {
        path: "src/auth/callback.ts".into(),
        lines: Some((12, 13)),
    };
    let lines = "export async function callback(request: Request) {\n}";
    call(thread, at, *number, read, lines);
    thread.apply(at, Event::ContextChanged { used: 40_000 });
}

fn call(thread: &mut Thread, at: Millis, number: u32, tool: Tool, output: &str) {
    let call = CallId(number);
    let output = output.to_owned();
    for event in [
        Event::ToolStarted { call, tool },
        Event::ToolOutput { call, output },
        Event::ToolEnded {
            call,
            succeeded: true,
        },
    ] {
        thread.apply(at, event);
    }
}

fn diff(path: &'static str) -> FileDiff {
    let line = |change, text: &'static str| DiffLine {
        change,
        number: 41,
        text: text.into(),
    };
    FileDiff::new(
        path.into(),
        vec![
            line(Change::Removed, "let step = span / count;"),
            line(Change::Added, "let step = round_step(span / count);"),
        ],
    )
}

/// OMP as the tests have it, or Pi: it starts a process for whoever asks,
/// keeps what that is told, and says what the test has it say. It is their
/// editors too, which keep what was opened in them, and their shell.
#[derive(Default)]
pub(crate) struct Fake {
    /// What is in Pi's place beside it; Pi is not installed without one.
    pi: Option<Arc<Fake>>,
    /// It is not installed.
    missing: bool,
    processes: Mutex<Vec<Process>>,
    /// What it prints for the arguments it is run with.
    pub(crate) prints: Mutex<BTreeMap<String, String>>,
    /// What it was given to read as it was run.
    pub(crate) given: Mutex<Vec<String>>,
    /// The arguments and the variables of each run.
    pub(crate) ran: Mutex<Vec<Run>>,
    /// Each path an editor was started with, after the editor's name.
    pub(crate) opened: Mutex<Vec<String>>,
    /// What makes the sound of a speech, and what plays one, in their order.
    begun: Mutex<Vec<Begun>>,
    players: Mutex<Vec<Begun>>,
    /// The shells that were started, in their order.
    pub(crate) shells: Mutex<Vec<Arc<FakeShell>>>,
    /// Where the app looks for what agents used: nowhere, unless a test says.
    pub(crate) places: Mutex<Places>,
    /// There as often as the computer is kept awake.
    awake: Arc<()>,
    /// What is to answer within a time does not.
    pub(crate) hangs: AtomicBool,
    /// It runs code of the folder it is started in.
    pub(crate) loads_code: AtomicBool,
    /// Where its conversations are kept.
    pub(crate) sessions: Mutex<PathBuf>,
    /// What its app is asked from outside.
    pub(crate) calls: Mutex<Option<Calls>>,
    /// The other end of the line to the user's phones, once that runs.
    pub(crate) line: Mutex<Option<Far<computer::Order, computer::Event>>>,
    /// What the next ones are called; empty for bash.
    pub(crate) shell_name: Mutex<&'static str>,
    /// That of the line to a phone's computer.
    to_computer: Mutex<Option<Far<link::phone::Order, link::phone::Event>>>,
    /// How the user's phones are as the app starts.
    pub(crate) phones: Mutex<phones::State>,
}

/// The network and who is at the other end, as the app has them before it.
pub(crate) struct Far<Order, Event> {
    pub(crate) orders: UnboundedReceiver<Order>,
    pub(crate) events: UnboundedSender<Event>,
}

/// A line, with the other end of it in `far`.
fn line<Order, Event>(far: &Mutex<Option<Far<Order, Event>>>) -> link::Line<Order, Event> {
    let (orders, told) = unbounded_channel();
    let (events, hears) = unbounded_channel();
    *far.lock().unwrap() = Some(Far {
        orders: told,
        events,
    });
    link::Line {
        orders,
        events: hears,
    }
}

/// A computer that a phone may be paired with.
pub(crate) fn desk() -> Paired {
    let key = iroh::SecretKey::from_bytes(&[7; 32]).public();
    Paired {
        key: Key(*key.as_bytes()),
        name: "Desk".into(),
        place: Place::default(),
    }
}

/// What a computer tells of the document of this name.
pub(crate) fn document(name: &str, set: Value) -> ToPhone {
    ToPhone::Is(vec![docs::Change {
        name: name.to_owned(),
        set: docs::fields(&set),
        ..docs::Change::default()
    }])
}

type Run = (String, Vec<(String, String)>);

/// Something that runs on its own.
struct Begun {
    /// What it was given to read.
    input: Vec<u8>,
    /// The file it is to write, if one.
    out: Option<String>,
    /// Whom its end is told.
    ended: Mutex<Option<Ended>>,
    /// Gone as it is to end.
    held: Weak<()>,
}

impl Begun {
    fn new(input: &[u8], out: Option<&str>, ended: Ended) -> (Self, Box<dyn Any>) {
        let held = Arc::new(());
        let begun = Self {
            input: input.to_vec(),
            out: out.map(str::to_owned),
            ended: Mutex::new(Some(ended)),
            held: Arc::downgrade(&held),
        };
        (begun, Box::new(held))
    }

    fn end(&self, complaint: Option<&str>) {
        let ended = self.ended.lock().unwrap().take().expect("it goes on");
        ended(complaint.map_or(Ok(()), |why| Err(why.to_owned())));
    }
}

struct Process {
    folder: String,
    args: Vec<String>,
    heard: Heard,
    told: Arc<Mutex<Told>>,
}

#[derive(Default)]
struct Told {
    lines: Vec<Line>,
    /// Its pipe was dropped.
    ended: bool,
    killed: bool,
}

struct Kept(Arc<Mutex<Told>>);

impl Pipe for Kept {
    fn send(&self, line: Line) {
        self.0.lock().unwrap().lines.push(line);
    }

    fn kill(&self) {
        self.0.lock().unwrap().killed = true;
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.lock().unwrap().ended = true;
    }
}

impl Programs for Fake {
    fn path(&self) -> Option<String> {
        (!self.missing).then(|| "/usr/bin/agent".to_owned())
    }

    fn loads_code(&self) -> bool {
        self.loads_code.load(Ordering::Relaxed)
    }

    fn start(
        &self,
        folder: &str,
        args: &[String],
        _: &[(String, String)],
        _: Ends,
        heard: Heard,
    ) -> Result<Box<dyn Pipe>, String> {
        if self.missing {
            return Err("Pi was not found on this computer.".to_owned());
        }
        if folder.ends_with("gone") {
            return Err(format!("{folder} is not there."));
        }
        let told = Arc::new(Mutex::new(Told::default()));
        self.processes.lock().unwrap().push(Process {
            folder: folder.to_owned(),
            args: args.to_vec(),
            heard,
            told: told.clone(),
        });
        Ok(Box::new(Kept(told)))
    }

    fn run(&self, args: &[&str], env: &[(String, String)], input: &str) -> Result<Ran, String> {
        let args = args.join(" ");
        self.ran.lock().unwrap().push((args.clone(), env.to_vec()));
        if !input.is_empty() {
            self.given.lock().unwrap().push(input.to_owned());
        }
        let printed = self.prints.lock().unwrap().get(&args).cloned();
        Ok(Ran {
            succeeded: printed.is_some(),
            printed: printed.unwrap_or_default(),
            complaint: "It is not there.".to_owned(),
        })
    }

    /// It takes as long as the test has it.
    fn ask_within(&self, args: &[&str], _: Duration) -> Result<String, String> {
        let printed = self.ask(args);
        while self.hangs.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
        printed
    }

    fn begin(&self, args: &[&str], input: &str, ended: Ended) -> Result<Box<dyn Any>, String> {
        let mut args = args.iter().skip_while(|of| **of != "--out");
        let out = args.nth(1).copied();
        let (begun, held) = Begun::new(input.as_bytes(), out, ended);
        self.begun.lock().unwrap().push(begun);
        Ok(held)
    }

    fn play(&self, samples: Vec<u8>, ended: Ended) -> Result<Box<dyn Any>, String> {
        let (begun, held) = Begun::new(&samples, None, ended);
        self.players.lock().unwrap().push(begun);
        Ok(held)
    }

    fn microphones(&self) -> Result<String, String> {
        self.ask(&["microphones"])
    }

    fn sessions(&self) -> PathBuf {
        self.sessions.lock().unwrap().clone()
    }
}

impl Editors for Fake {
    fn find(&self) -> Vec<Editor> {
        let there = [("zed", "Zed"), ("vscode", "VS Code")];
        let editor = |(slug, name)| Editor {
            slug,
            name,
            program: slug.into(),
        };
        there.map(editor).into()
    }

    /// VS Code is broken.
    fn open(&self, editor: &Editor, path: &str) -> Result<(), String> {
        if editor.slug == "vscode" {
            return Err("VS Code did not start.".to_owned());
        }
        let opened = format!("{} {path}", editor.name);
        self.opened.lock().unwrap().push(opened);
        Ok(())
    }
}

impl Carrier for Fake {
    fn computer(&self, _: PathBuf) -> link::Line<computer::Order, computer::Event> {
        line(&self.line)
    }

    fn phone(&self, _: PathBuf) -> link::Line<link::phone::Order, link::phone::Event> {
        line(&self.to_computer)
    }
}

impl Awake for Fake {
    fn hold(&self) -> Result<Box<dyn Any + Send>, String> {
        Ok(Box::new(self.awake.clone()))
    }
}

impl Shells for Fake {
    fn start(
        &self,
        folder: &str,
        size: TerminalSize,
        output: Arc<Output>,
        _: bool,
    ) -> Result<Arc<dyn Shell>, String> {
        if folder.ends_with("gone") {
            return Err(format!("{folder} is not there."));
        }
        let name = match *self.shell_name.lock().unwrap() {
            "" => "bash",
            name => name,
        };
        let shell = Arc::new(FakeShell {
            name,
            folder: folder.to_owned(),
            output,
            foreground: Mutex::default(),
            jobs: Mutex::default(),
            typed: Mutex::default(),
            size: Mutex::new(size),
            slow: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        });
        self.shells.lock().unwrap().push(shell.clone());
        Ok(shell)
    }
}

/// A shell as the tests have it: it keeps what is typed, and writes what the
/// test has it write to its `output`.
pub(crate) struct FakeShell {
    name: &'static str,
    pub(crate) folder: String,
    pub(crate) output: Arc<Output>,
    pub(crate) foreground: Mutex<Foreground>,
    /// Those behind it.
    pub(crate) jobs: Mutex<Vec<u32>>,
    typed: Mutex<Vec<u8>>,
    pub(crate) size: Mutex<TerminalSize>,
    /// It takes its time to end.
    pub(crate) slow: AtomicBool,
    ended: AtomicBool,
}

impl Shell for FakeShell {
    fn name(&self) -> &str {
        self.name
    }

    fn write(&self, bytes: Vec<u8>) {
        self.typed.lock().unwrap().extend(bytes);
    }

    fn resize(&self, size: TerminalSize) {
        *self.size.lock().unwrap() = size;
    }

    fn foreground(&self, behind: bool) -> Option<Foreground> {
        let is = self.foreground.lock().unwrap().clone();
        let tells = behind || matches!(is, Foreground::Program(_));
        tells.then_some(is)
    }

    fn jobs(&self, _: bool) -> Vec<u32> {
        self.jobs.lock().unwrap().clone()
    }

    fn left_of(&self, jobs: &[u32]) -> Vec<u32> {
        let mut left = self.jobs(true);
        left.retain(|job| jobs.contains(job));
        left
    }

    fn end(&self) {
        if self.slow.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        self.ended.store(true, Ordering::Relaxed);
    }
}

impl FakeShell {
    /// What was typed since this was last asked.
    pub(crate) fn typed(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.typed.lock().unwrap())).unwrap()
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

impl Fake {
    /// OMP, with `pi` in Pi's place beside it.
    pub(crate) fn beside(pi: Arc<Self>) -> Self {
        Self {
            pi: Some(pi),
            ..Self::default()
        }
    }

    /// Whether the computer is kept awake.
    pub(crate) fn keeps_awake(&self) -> bool {
        Arc::strong_count(&self.awake) > 1
    }

    /// The shell of this number, from 0.
    pub(crate) fn shell(&self, number: usize) -> Arc<FakeShell> {
        self.shells.lock().unwrap()[number].clone()
    }

    /// All that was to be spoken.
    pub(crate) fn spoken(&self) -> Vec<String> {
        let begun = self.begun.lock().unwrap();
        let said = begun.iter().map(|of| String::from_utf8(of.input.clone()));
        said.collect::<Result<_, _>>().unwrap()
    }

    /// The sound of the speech of this number, from 0, is there, and `loud`.
    pub(crate) fn has_made(&self, number: usize, loud: i16) {
        let begun = self.begun.lock().unwrap();
        fs::write(
            begun[number].out.as_ref().unwrap(),
            sound::wav(&loud.to_le_bytes()),
        )
        .unwrap();
        begun[number].end(None);
    }

    /// It could not be made, and why.
    pub(crate) fn has_not_made(&self, number: usize, why: &str) {
        self.begun.lock().unwrap()[number].end(Some(why));
    }

    /// The files of the sounds that were made and are still there.
    pub(crate) fn sound_files(&self) -> Vec<String> {
        let begun = self.begun.lock().unwrap();
        let files = begun.iter().filter_map(|of| of.out.clone());
        files.filter(|file| Path::new(file).exists()).collect()
    }

    /// How loud each sound is that was played.
    pub(crate) fn played(&self) -> Vec<i16> {
        let players = self.players.lock().unwrap();
        players.iter().map(|of| sound::peak(&of.input)).collect()
    }

    /// How many sounds play.
    pub(crate) fn plays(&self) -> usize {
        let players = self.players.lock().unwrap();
        let goes_on =
            |of: &&Begun| of.held.strong_count() > 0 && of.ended.lock().unwrap().is_some();
        players.iter().filter(goes_on).count()
    }

    /// The sound of this number, from 0, is over, or failed with this.
    pub(crate) fn has_played(&self, number: usize, complaint: Option<&str>) {
        self.players.lock().unwrap()[number].end(complaint);
    }

    /// How many processes were started.
    pub(crate) fn started(&self) -> usize {
        self.processes.lock().unwrap().len()
    }

    /// What the last process was started with, in one line.
    pub(crate) fn args(&self) -> String {
        let processes = self.processes.lock().unwrap();
        processes.last().expect("one was started").args.join(" ")
    }

    /// Where the last process was started.
    pub(crate) fn folder(&self) -> String {
        let processes = self.processes.lock().unwrap();
        processes.last().expect("one was started").folder.clone()
    }

    /// Whether the process of this number, from 0, was told to end.
    pub(crate) fn ended(&self, process: usize) -> bool {
        self.processes.lock().unwrap()[process]
            .told
            .lock()
            .unwrap()
            .ended
    }

    /// Whether the last process was killed at once.
    pub(crate) fn killed(&self) -> bool {
        let processes = self.processes.lock().unwrap();
        let last = processes.last().expect("one was started");
        last.told.lock().unwrap().killed
    }

    /// What the last process was told since this was last asked.
    pub(crate) fn told(&self) -> Vec<Line> {
        let processes = self.processes.lock().unwrap();
        let last = processes.last().expect("one was started");
        std::mem::take(&mut last.told.lock().unwrap().lines)
    }

    /// The computer of the phone this is on tells it this.
    pub(crate) fn computer_tells(&self, event: link::phone::Event) {
        let line = self.to_computer.lock().unwrap();
        line.as_ref().unwrap().events.send(event).unwrap();
    }

    /// What the line of the phone this is on was told since.
    pub(crate) fn computer_is_told(&self) -> Vec<link::phone::Order> {
        let mut line = self.to_computer.lock().unwrap();
        let orders = &mut line.as_mut().unwrap().orders;
        std::iter::from_fn(|| orders.try_recv().ok()).collect()
    }

    /// The last process says this.
    pub(crate) fn says(&self, said: Value) {
        self.says_from(self.started() - 1, said);
    }

    /// The process of this number, from 0, says this.
    pub(crate) fn says_from(&self, process: usize, said: Value) {
        (self.processes.lock().unwrap()[process].heard)(Frame::Said(said));
    }

    /// The last process tells of its state: it is ready.
    pub(crate) fn is_ready(&self, model: &str) {
        let (provider, id) = model.split_once('/').expect("a selector");
        self.says(json!({
            "type": "response", "id": "state", "command": "get_state", "success": true,
            "data": { "sessionId": "s-1", "model": { "provider": provider, "id": id } },
        }));
    }

    /// The process of this number, from 0, is gone.
    pub(crate) fn is_gone(&self, process: usize, complaint: &str) {
        let processes = self.processes.lock().unwrap();
        (processes[process].heard)(Frame::Gone(complaint.to_owned()));
    }

    /// The id of the prompt that was among what it was `told`.
    pub(crate) fn prompt(told: &[Line]) -> Option<String> {
        told.iter().find_map(|line| match line {
            Line::Prompt { id, .. } => Some(id.clone()),
            Line::Json(_) => None,
        })
    }
}

/// A folder with files in it, for as long as this is there.
pub(crate) struct Folder(PathBuf);

impl Folder {
    /// `name` is one test's alone. Each file is its path and what is in it.
    pub(crate) fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let folder = format!("618code-{name}-{}", std::process::id());
        let folder = Self(std::env::temp_dir().join(folder));
        for (path, contents) in files {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        folder
    }

    /// The same as a repository, all of them in its first commit.
    pub(crate) fn repository(name: &str, files: &[(&str, &str)]) -> Self {
        let folder = Self::new(name, files);
        folder.git(&["init", "-q", "-b", "main"]);
        folder.git(&["add", "-A"]);
        folder.git(&["commit", "-qm", "First"]);
        folder
    }

    pub(crate) fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .current_dir(&self.0)
            // Some systems have Git LFS set up for everybody.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=a", "-c", "user.email=a@b"])
            .args(args)
            .output();
        let done = done.unwrap();
        let why = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "git {args:?}: {why}");
    }

    /// Has every `git` wait that compares files in the repository at `within`:
    /// where it looks how they are to be read there is a pipe.
    #[cfg(unix)]
    pub(crate) fn gate(&self, within: &str) -> Gate {
        let gate = self.gate_at(&format!("{within}/.git/gate"));
        let set = ["config", "core.attributesFile", gate.at.to_str().unwrap()];
        self.git(&[&["-C", within], &set[..]].concat());
        gate
    }

    /// Has whoever reads the file at `path` wait.
    #[cfg(unix)]
    pub(crate) fn gate_at(&self, path: &str) -> Gate {
        let at = self.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        Gate::new(at)
    }

    /// Has the app itself wait that looks which branch it is on, as on a
    /// computer that does not answer: there is a pipe in the place of `.git`.
    #[cfg(target_os = "linux")]
    pub(crate) fn hangs(&self) -> Gate {
        Gate::new(self.join(".git"))
    }
}

/// What a `git`, or a read of the app's, waits at ([`Folder::gate`]).
#[cfg(unix)]
pub(crate) struct Gate {
    at: PathBuf,
    /// The other end, for as long as one is to wait.
    held: Option<fs::File>,
}

#[cfg(unix)]
impl Gate {
    fn new(at: PathBuf) -> Self {
        let made = Command::new("mkfifo").arg(&at).status();
        assert!(made.unwrap().success());
        Self { at, held: None }
    }

    /// How many wait at it by now.
    #[cfg(target_os = "linux")]
    pub(crate) fn waiting(&mut self) -> usize {
        assert!(self.is_waited_at());
        let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
        let here = |of: &fs::DirEntry| fs::read_link(of.path()).is_ok_and(|to| to == self.at);
        // The other end is open too.
        open.filter(here).count() - 1
    }

    /// Whether one does by now. It goes on doing so.
    pub(crate) fn is_waited_at(&mut self) -> bool {
        use std::os::unix::fs::OpenOptionsExt;
        // Without waiting it can only be opened where somebody reads.
        let without_waiting = rustix::fs::OFlags::NONBLOCK.bits() as i32;
        self.held = self.held.take().or_else(|| {
            let mut options = fs::File::options();
            options.write(true).custom_flags(without_waiting);
            options.open(&self.at).ok()
        });
        self.held.is_some()
    }

    /// Lets all of them through, and those to come.
    pub(crate) fn open(mut self) {
        self.is_waited_at();
        fs::remove_file(&self.at).unwrap();
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let mut removed = fs::remove_dir_all(&self.0);
        // On Windows nothing goes that a `git` still works in.
        let began = Instant::now();
        while cfg!(windows) && removed.is_err() && began.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
            removed = fs::remove_dir_all(&self.0);
        }
        if !std::thread::panicking() {
            removed.unwrap();
        }
    }
}

/// What each app of the tests runs on, by its number: an app is made on a
/// thread of its own, of plain data.
static BENCHES: Mutex<Vec<Bench>> = Mutex::new(Vec::new());

#[derive(Clone)]
struct Bench {
    fake: Arc<Fake>,
    /// It begins with what is kept, not with the test world.
    empty: bool,
    /// It is laid out for a phone, and begins with its model changed so.
    phone: Option<fn(&mut Model)>,
}

#[derive(Debug, Clone, PartialEq, Props)]
pub(crate) struct TestAppProps {
    bench: Prop<u32>,
}

/// The root of an app on the test world or, `empty`, on what is kept, with
/// `fake` in OMP's place.
pub(crate) fn root(fake: Arc<Fake>, empty: bool) -> nsh_engine::Root {
    on(Bench {
        fake,
        empty,
        phone: None,
    })
}

/// The same laid out for a phone, with `change` made to the model it begins
/// with.
pub(crate) fn phone_root(fake: Arc<Fake>, empty: bool, change: fn(&mut Model)) -> nsh_engine::Root {
    on(Bench {
        fake,
        empty,
        phone: Some(change),
    })
}

fn on(what: Bench) -> nsh_engine::Root {
    let mut benches = BENCHES.lock().unwrap();
    let bench = benches.len() as u32;
    benches.push(what);
    nsh_engine::Root::new::<TestApp>(move || TestAppProps {
        bench: bench.into(),
    })
}

#[component]
pub(crate) fn TestApp(props: TestAppProps) -> impl IntoElement {
    let bench = props.bench.get_untracked() as usize;
    let Bench { fake, empty, phone } = BENCHES.lock().unwrap()[bench].clone();
    let layout = storage::load_layout();
    let settings = storage::load_settings();
    let epoch = Store::epoch();
    let mut model = if empty {
        let work = storage::load_work();
        Model::new(settings, &work, epoch, layout.as_ref())
    } else {
        model(settings, layout.as_ref())
    };
    model.capri.talk = storage::load_talk(epoch);
    model.phones = std::mem::take(&mut fake.phones.lock().unwrap());
    if model.phones.paired.is_empty() {
        model.phones.paired = storage::load_phones();
    }
    let places = fake.places.lock().unwrap().clone();
    let missing = || {
        Arc::new(Fake {
            missing: true,
            ..Fake::default()
        })
    };
    let reached = Reached {
        omp: fake.clone(),
        pi: fake.pi.clone().unwrap_or_else(missing),
    };
    let calls = fake.calls.lock().unwrap().take();
    let calls = calls.unwrap_or_else(|| unbounded_channel().1);
    let computer = Computer {
        editors: fake.clone(),
        shells: fake.clone(),
        carrier: fake.clone(),
        awake: fake,
        places,
    };
    let Some(change) = phone else {
        return crate::root(model, epoch, reached, computer, calls).into_element();
    };
    shell::phone::draw_here();
    change(&mut model);
    let store = crate::provided(model, epoch, reached, computer, calls);
    shell::phone::app(store).into_element()
}

/// The words for a decision, as OMP offers them.
pub(crate) fn words(decision: Decision) -> &'static str {
    match decision {
        Decision::AllowOnce => "Approve",
        Decision::AllowAlways => "Approve bash for this session",
        Decision::Deny => "Deny",
    }
}
