//! Whole sessions as Pi 1.10 had them, in `session.jsonl` and `room.jsonl`:
//! what the app and Pi told each other, line by line with the time, but for
//! the lines and the parts of them that the adapter passes over. They are
//! played to the app, which is then started again and told what Pi kept.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::agent::{Agent, Effort, Millis, Permission, ThreadId};
use crate::agents::Heard;
use crate::model::conversation::{CallState, EntryKind, ToolCall};
use crate::model::projects::{Project, ProjectId};
use crate::model::saved::Work;
use crate::model::settings::{Profile, ProfileId, Settings};
use crate::model::thread::{Draft, Known};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Effect, Message, Model, WindowId, select, update};
use crate::pi::Pi;
use crate::testing::Fake;

/// How far a time in the past may be from what it was, in milliseconds.
const NEAR: Millis = 60;

struct App {
    model: Model,
    pi: Pi,
    fake: Arc<Fake>,
    hears: UnboundedReceiver<Heard>,
    now: Millis,
}

fn settings() -> Settings {
    let selector = "fireworks/accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast";
    Settings {
        profiles: vec![Profile {
            id: ProfileId(0),
            name: "Pi".into(),
            agent: Agent::Pi,
            model: selector.into(),
            effort: Effort::Low,
            permission: Permission::Full,
        }],
        ..Settings::default()
    }
}

impl App {
    fn new(work: &Work, epoch: Millis) -> Self {
        let fake = Arc::new(Fake::default());
        let (heard, hears) = unbounded_channel();
        Self {
            model: Model::new(settings(), work, epoch, None),
            pi: Pi::new(fake.clone(), heard, epoch),
            fake,
            hears,
            now: 0,
        }
    }

    /// Carries out what comes of a message, as the store does.
    fn tell(&mut self, message: Message) {
        let effects = update(&mut self.model, self.now, message).effects;
        for effect in effects {
            if let Effect::Order(order) = effect {
                let mut reports = Vec::new();
                self.pi.order(self.now, order, &mut reports);
                self.tell(Message::Agents(reports));
            }
        }
    }

    fn says(&mut self, said: Value) {
        self.fake.says(said);
        let mut reports = Vec::new();
        while let Ok(heard) = self.hears.try_recv() {
            self.pi.take(self.now, heard, &mut reports);
        }
        self.tell(Message::Agents(reports));
    }

    /// The rows of the thread, and what each says it took.
    fn rows(&self, thread: ThreadId) -> Vec<(String, Millis)> {
        let entries = self.model.threads[&thread].conversation.iter();
        let row = |kind: &EntryKind| match kind {
            EntryKind::User { text, .. } => (format!("user {text}"), 0),
            EntryKind::Thinking { text, .. } => (format!("thought {text}"), 0),
            EntryKind::Assistant { text, .. } => (format!("said {text}"), 0),
            EntryKind::Tool(ToolCall {
                tool,
                output,
                state,
                ..
            }) => {
                let (state, took) = match state {
                    CallState::Ended { succeeded, took } => (format!("ended {succeeded}"), *took),
                    state => (format!("{state:?}"), 0),
                };
                (format!("{tool:?} {output:?} {state}"), took)
            }
            EntryKind::TurnEnd {
                outcome,
                took,
                spent,
            } => (format!("{outcome:?} {spent:?}"), *took),
            other => (format!("{other:?}"), 0),
        };
        entries.map(|(_, entry)| row(&entry.kind)).collect()
    }
}

/// The rows as they were while it went on, and after a restart.
fn replay(session: &str) -> [Vec<(String, Millis)>; 2] {
    let lines = session.lines();
    let lines: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let epoch = lines[0]["at"].as_i64().unwrap();
    let mut app = App::new(&Work::default(), epoch);
    app.model.projects = vec![Project::new(ProjectId(0), "/home/me/app".to_owned())];
    app.tell(Message::Threads(ThreadMessage::Started {
        window: WindowId::MAIN,
        profile: None,
        project: None,
    }));
    let thread = select::current(&app.model, WindowId::MAIN).unwrap();
    // The app starts Pi as the first message is sent: what Pi said before
    // that comes then.
    let mut early = Vec::new();
    // What the prompts are called here, by what they were.
    let mut ids: HashMap<&str, String> = HashMap::new();
    for line in &lines[..lines.len() - 1] {
        app.now = line["at"].as_i64().unwrap() - epoch;
        let sent = &line["sent"];
        match sent["type"].as_str() {
            Some("prompt") => {
                let draft = Draft {
                    text: sent["message"].as_str().unwrap().to_owned(),
                    ..Draft::default()
                };
                app.tell(Message::Threads(ThreadMessage::Prompted(thread, draft)));
                for said in early.drain(..) {
                    app.says(said);
                }
                let id = Fake::prompt(&app.fake.told()).expect("it is sent at once");
                ids.insert(sent["id"].as_str().unwrap(), id);
            }
            Some("abort") => app.tell(Message::Threads(ThreadMessage::Stopped(thread))),
            _ => {}
        }
        let mut said = line["said"].clone();
        if said.is_null() {
            continue;
        }
        if let Some((id, after)) = said["id"].as_str().map(|id| id.split_at(id.len().min(2)))
            && let Some(id) = ids.get(id)
        {
            said["id"] = format!("{id}{after}").into();
        }
        if ids.is_empty() {
            early.push(said);
        } else {
            app.says(said);
        }
    }
    assert!(!app.model.threads[&thread].status.in_turn());
    let live = app.rows(thread);

    let kept = serde_json::to_string(&app.model.work(epoch)).unwrap();
    let mut app = App::new(&serde_json::from_str(&kept).unwrap(), epoch);
    app.tell(Message::Threads(ThreadMessage::Shown(thread)));
    assert!(app.fake.args().contains("--session-id"));
    let state = lines.iter().find(|line| line["said"]["id"] == "state");
    app.says(state.unwrap()["said"].clone());
    app.says(lines.last().unwrap()["said"].clone());
    assert_eq!(app.model.threads[&thread].known, Known::Whole);
    [live, app.rows(thread)]
}

/// Whether a row is after a restart as it was. Of what was said as the user
/// stopped it, a past has the last words too.
fn is_same(live: &(String, Millis), past: &(String, Millis)) -> bool {
    let cut_off = live.0.starts_with("said ") && past.0.starts_with(&live.0);
    (live.0 == past.0 || cut_off) && (live.1 - past.1).abs() <= NEAR
}

#[test]
fn a_session_has_the_same_rows_and_figures_after_a_restart() {
    let [live, past] = replay(include_str!("session.jsonl"));
    for (live, past) in live.iter().zip(&past) {
        assert!(is_same(live, past), "\n{live:?}\n{past:?}");
    }
    assert_eq!(live.len(), past.len());
    let has = |row: &str| live.iter().any(|(says, _)| says.contains(row));
    for row in [
        "lines: Some((2, 3))",
        "println!(\\\"2\\\")",
        "Command exited with code 3",
        "\"hi\\n\" Stopped",
        "user /greet Bob",
        "user /go",
        "said blue",
    ] {
        assert!(has(row), "{row}: {live:#?}");
    }
    // What was stopped took no longer than until then.
    let stopped = live.iter().filter(|(says, _)| says.starts_with("Stopped"));
    assert_eq!(stopped.count(), 2);
}

#[test]
fn room_that_pi_makes_in_the_middle_of_a_turn_is_a_row_of_it() {
    let [live, past] = replay(include_str!("room.jsonl"));
    for (live, past) in live.iter().zip(&past) {
        assert!(is_same(live, past), "\n{live:?}\n{past:?}");
    }
    assert_eq!(live.len(), past.len());
    let made = live.iter().filter(|(says, _)| says.starts_with("MadeRoom"));
    assert_eq!(made.count(), 1);
    // The summary cost something too.
    assert!(live.last().unwrap().0.starts_with("Finished"));
}
