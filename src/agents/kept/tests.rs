//! What is told of a thread that nothing runs for, and when its agent begins.

use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::agent::{Effort, Limits, Past, Permission};
use crate::omp::process::Line;
use crate::testing::{Fake, Folder};

const FILE: &str = "-app/2026_s-1.jsonl";
/// Longer than a process that nobody needs stays.
const LONG: Millis = 3_600_000;

/// The one thread of an app, whose agent keeps this in a file, if anything.
struct Bench {
    omp: Arc<Fake>,
    agents: Agents,
    hears: UnboundedReceiver<Heard>,
    folder: Option<Folder>,
}

impl Bench {
    fn new(name: &str, kept: Option<&str>) -> Self {
        let folder = kept.map(|kept| {
            let answer = json!({ "entries": [{
                "type": "message", "id": "a", "parentId": null,
                "message": { "role": "user", "timestamp": 5, "content": kept },
            }] });
            let text = kept::file_of(&answer, "s-1", "/home/me/app");
            Folder::new(name, &[(FILE, &text)])
        });
        let omp = Arc::new(Fake::default());
        if let Some(folder) = &folder {
            *omp.sessions.lock().unwrap() = folder.to_path_buf();
        }
        let reached = Reached {
            omp: omp.clone(),
            pi: Arc::new(Fake::default()),
        };
        let (heard, hears) = unbounded_channel();
        Self {
            agents: Agents::new(&reached, &heard, 0),
            omp,
            hears,
            folder,
        }
    }

    fn order(&mut self, command: Command) -> Vec<Event> {
        let mut reports = Vec::new();
        let thread = ThreadId(1);
        self.agents
            .order(0, Order { thread, command }, &mut reports);
        reports.into_iter().map(|report| report.event).collect()
    }

    /// What comes of the next thing that is heard.
    fn hears(&mut self) -> Vec<Event> {
        let mut reports = Vec::new();
        let began = Instant::now();
        let heard = loop {
            if let Ok(heard) = self.hears.try_recv() {
                break heard;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "nothing comes");
            thread::sleep(Duration::from_millis(1));
        };
        self.agents.take(0, heard, &mut reports);
        reports.into_iter().map(|report| report.event).collect()
    }

    /// Another program goes on with the conversation after `parent`.
    fn goes_on(&self, parent: &str, id: &str, said: &str) {
        let entry = json!({
            "type": "message", "id": id, "parentId": parent,
            "message": { "role": "user", "timestamp": 9, "content": said },
        });
        self.writes(&format!("{entry}\n"));
    }

    fn writes(&self, more: &str) {
        let file = self.folder.as_ref().unwrap().join(FILE);
        let was = fs::read_to_string(&file).unwrap();
        fs::write(&file, was + more).unwrap();
    }

    /// The process rested for long, and is gone.
    fn rests(&mut self) -> Vec<Event> {
        self.agents.tidy(LONG, &mut Vec::new());
        let run = self.omp.started() - 1;
        assert!(self.omp.ended(run));
        self.omp.is_gone(run, "");
        [self.hears(), self.hears()].concat()
    }

    fn is_ready(&mut self) -> Vec<Line> {
        self.omp.is_ready("acme/one");
        self.hears();
        self.omp.told()
    }
}

fn in_folder(folder: &'static str) -> TurnSetup {
    TurnSetup {
        agent: Agent::Omp,
        folder: folder.into(),
        session: Some("s-1".into()),
        model: "acme/one".into(),
        effort: Effort::High,
        permission: Permission::Full,
        limits: Limits::default(),
        trust: None,
    }
}

fn remember() -> Command {
    Command::Remember(in_folder("/home/me/app"))
}

fn ready() -> Command {
    Command::Ready(in_folder("/home/me/app"))
}

fn begins() -> Event {
    Event::RunsWith(Some((Permission::Full, Limits::default())))
}

fn asks_past(told: &[Line]) -> bool {
    let asks = |line: &Line| matches!(line, Line::Json(line) if line["type"] == "get_entries");
    told.iter().any(asks)
}

/// The messages of the user's that are told of, as what.
fn said(events: &[Event]) -> Vec<String> {
    let past = |past: &[Past]| {
        let texts = past.iter().filter_map(|past| match past {
            Past::Prompt { text, .. } => Some(text.to_string()),
            _ => None,
        });
        texts.collect::<Vec<_>>().join(", ")
    };
    let told = events.iter().map(|event| match event {
        Event::Titled(title) => title.to_string(),
        Event::Remembered(Ok(all)) => format!("all: {}", past(all)),
        Event::Abreast => "abreast".to_owned(),
        Event::Changed => "changed".to_owned(),
        Event::Rests => "rests".to_owned(),
        Event::RunsWith(_) => "begins".to_owned(),
        other => panic!("{other:?}"),
    });
    told.collect()
}

const LOOKED: [&str; 3] = ["Look at colors", "all: Go", "rests"];

#[test]
fn a_past_comes_from_the_file_and_the_process_as_something_is_typed() {
    let mut bench = Bench::new("agents-file", Some("Go"));
    assert!(bench.order(remember()).is_empty());
    assert_eq!(said(&bench.hears()), LOOKED);
    assert_eq!(bench.omp.started(), 0);
    assert!(bench.order(ready()).is_empty());
    assert_eq!(said(&bench.hears()), ["abreast", "begins"]);
    assert!(!asks_past(&bench.is_ready()));
    assert_eq!(said(&bench.order(ready())), ["abreast"]);
    // One that runs has more to tell than the file may have yet.
    bench.order(remember());
    assert!(asks_past(&bench.omp.told()));
    assert_eq!(bench.omp.started(), 1);
}

#[test]
fn it_is_told_that_another_program_went_on_with_it_and_nothing_begins() {
    let mut bench = Bench::new("agents-added", Some("Go"));
    bench.order(remember());
    bench.hears();
    bench.goes_on("a", "b", "From a terminal");
    bench.order(ready());
    assert_eq!(said(&bench.hears()), ["changed"]);
    assert_eq!(bench.omp.started(), 0);
    // It is looked at as for the first time then, and what is typed waits.
    bench.order(remember());
    assert_eq!(said(&bench.order(ready())), ["abreast", "begins"]);
    let told = said(&bench.hears());
    assert_eq!(told, ["Look at colors", "all: Go, From a terminal"]);
}

#[test]
fn a_process_that_was_for_something_else_hides_nothing() {
    for is_gone in [false, true] {
        let mut bench = Bench::new(&format!("agents-between-{is_gone}"), Some("Go"));
        bench.order(remember());
        bench.hears();
        bench.goes_on("a", "b", "From a terminal");
        bench.order(Command::TellContext(in_folder("/home/me/app")));
        bench.is_ready();
        if is_gone {
            bench.omp.is_gone(0, "");
            bench.hears();
            assert_eq!(said(&bench.hears()), ["rests"]);
        }
        bench.order(ready());
        assert_eq!(said(&bench.hears()), ["changed"]);
    }
}

#[test]
fn the_file_of_a_thread_that_began_in_this_run_is_known_by_its_agent() {
    let mut bench = Bench::new("agents-new", Some("Go"));
    let mut setup = in_folder("/home/me/app");
    setup.session = None;
    bench.order(Command::TellContext(setup));
    bench.is_ready();
    bench.omp.is_gone(0, "");
    bench.hears();
    assert_eq!(said(&bench.hears()), ["rests"]);
    bench.goes_on("a", "b", "From a terminal");
    bench.order(ready());
    assert_eq!(said(&bench.hears()), ["changed"]);
}

#[test]
fn what_a_process_wrote_itself_is_no_news_as_it_rested() {
    let mut bench = Bench::new("agents-rested", Some("Go"));
    bench.order(remember());
    bench.hears();
    bench.order(ready());
    bench.hears();
    bench.is_ready();
    bench.goes_on("a", "b", "Here");
    assert_eq!(said(&bench.rests()), ["rests"]);
    bench.order(ready());
    assert_eq!(said(&bench.hears()), ["abreast", "begins"]);
    bench.is_ready();
    assert_eq!(said(&bench.rests()), ["rests"]);
    bench.goes_on("b", "c", "There");
    bench.order(ready());
    assert_eq!(said(&bench.hears()), ["changed"]);
}

#[cfg(unix)]
#[test]
fn a_folder_that_does_not_answer_is_waited_for_once() {
    let mut bench = Bench::new("agents-hangs", Some("Go"));
    // It opens once somebody writes to it, which nobody does.
    let folder = bench.folder.as_ref().unwrap();
    let pipe = folder.join("-app/2027_later.jsonl");
    let made = std::process::Command::new("mkfifo").arg(pipe).status();
    assert!(made.unwrap().success());
    bench.order(remember());
    assert_eq!(said(&bench.hears()), ["begins"]);
    assert!(asks_past(&bench.is_ready()));
    // The next one is not waited for.
    let began = Instant::now();
    let thread = ThreadId(2);
    let command = remember();
    let mut reports = Vec::new();
    bench
        .agents
        .order(0, Order { thread, command }, &mut reports);
    bench.hears();
    assert!(began.elapsed() < PATIENCE);
    assert_eq!(bench.omp.started(), 2);
}

#[test]
fn a_file_that_is_gone_takes_nothing_away() {
    let mut bench = Bench::new("agents-gone-since", Some("Go"));
    bench.order(remember());
    bench.hears();
    fs::remove_file(bench.folder.as_ref().unwrap().join(FILE)).unwrap();
    bench.order(ready());
    assert_eq!(said(&bench.hears()), ["abreast", "begins"]);
}

#[test]
fn the_agent_is_asked_where_there_is_no_file() {
    let mut bench = Bench::new("agents-none", None);
    bench.order(remember());
    assert_eq!(bench.hears(), [begins()]);
    assert!(asks_past(&bench.is_ready()));
    assert_eq!(bench.omp.started(), 1);
}

#[test]
fn it_is_asked_with_the_permission_that_was_chosen_meanwhile() {
    let mut bench = Bench::new("agents-lowered", None);
    bench.order(remember());
    let mut setup = in_folder("/home/me/app");
    setup.permission = Permission::Ask;
    bench.order(Command::Permit(setup.clone()));
    let begins = [Event::RunsWith(Some((Permission::Ask, setup.limits)))];
    assert_eq!(bench.hears(), begins);
    assert!(bench.omp.args().contains("--approval-mode always-ask"));
}

#[test]
fn a_past_is_there_whatever_becomes_of_the_agent() {
    // It ends as it starts.
    let mut bench = Bench::new("agents-ends", Some("Go"));
    bench.order(remember());
    bench.order(ready());
    assert_eq!(said(&bench.hears()), LOOKED[..2]);
    bench.omp.is_gone(0, "No.");
    bench.hears();
    assert_eq!(said(&bench.hears()), ["rests"]);
    // It cannot be started: that is said without a file, or of a message.
    let gone = in_folder("/home/me/gone");
    let why = "/home/me/gone is not there.";
    let mut bench = Bench::new("agents-gone", None);
    bench.order(Command::Remember(gone.clone()));
    let told = [Event::Remembered(Err(why.into())), Event::Rests];
    assert_eq!(bench.hears(), told);
    let text = kept_in(&gone.folder);
    let folder = Folder::new("agents-gone-file", &[(FILE, &text)]);
    *bench.omp.sessions.lock().unwrap() = folder.to_path_buf();
    assert!(bench.order(Command::Remember(gone.clone())).is_empty());
    assert_eq!(said(&bench.hears()), ["Look at colors", "all: ", "rests"]);
    bench.order(Command::Ready(gone.clone()));
    assert_eq!(said(&bench.hears()), ["abreast"]);
    assert_eq!(said(&bench.hears()), ["rests"]);
    let told = bench.order(Command::Prompt {
        text: "Go".into(),
        files: Vec::new(),
        setup: gone,
    });
    assert_eq!(told[0], Event::NotTaken);
}

fn kept_in(folder: &str) -> String {
    kept::file_of(&json!({ "entries": [] }), "s-1", folder)
}

#[test]
fn one_that_left_meanwhile_is_told_nothing() {
    let mut bench = Bench::new("agents-left", Some("Go"));
    bench.order(remember());
    bench.order(Command::Leave);
    assert!(bench.hears().is_empty());
}
