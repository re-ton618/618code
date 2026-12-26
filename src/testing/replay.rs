//! Whole sessions with an agent, line by line as they were: what the user did
//! (`user`), what the app told the program (`told`, or `sent`, which is both)
//! and what that said (`said`), with the time. The lines and the parts of them
//! that the adapters pass over are left out. One is played to the app, which is
//! then started again and told what the agent kept, the last line: by the agent,
//! and by the file of it.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::{Fake, Folder};
use crate::agent::{Agent, Effort, Limits, Millis, Permission, ThreadId};
use crate::agents::{Agents, Heard, Reached};
use crate::kept;
use crate::model::chat::{Message as ChatMessage, Scroll};
use crate::model::conversation::{CallState, EntryId, EntryKind, ToolCall};
use crate::model::projects::{Project, ProjectId};
use crate::model::saved::Work;
use crate::model::settings::{Profile, ProfileId, Settings};
use crate::model::thread::{Draft, Known};
use crate::model::threads::Message as ThreadMessage;
use crate::model::turns::Row as Place;
use crate::model::{Effect, Message, Model, WindowId, select, side_questions, update};
use crate::omp::process::Line;

/// How far a time in the past may be from what it was, in milliseconds.
const NEAR: Millis = 60;

/// A row of a conversation, and how long it took.
pub(crate) type Row = (String, Millis);

struct App {
    model: Model,
    agents: Agents,
    fake: Arc<Fake>,
    hears: UnboundedReceiver<Heard>,
    now: Millis,
}

/// Only `agent`, with the model the sessions were had with.
fn settings(agent: Agent) -> Settings {
    let provider = match agent {
        Agent::Omp => "fireworks-ultra",
        Agent::Pi => "fireworks",
    };
    let model = format!("{provider}/accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast");
    Settings {
        profiles: vec![Profile {
            id: ProfileId(0),
            name: agent.name().into(),
            agent,
            model: model.into(),
            effort: Effort::Low,
            permission: Permission::Full,
            limits: Limits::default(),
        }],
        ..Settings::default()
    }
}

impl App {
    fn new(agent: Agent, work: &Work, epoch: Millis) -> Self {
        let fake = Arc::new(Fake::default());
        let (heard, hears) = unbounded_channel();
        let reached = Reached {
            omp: fake.clone(),
            pi: fake.clone(),
        };
        Self {
            model: Model::new(settings(agent), work, epoch, None),
            agents: Agents::new(&reached, &heard, epoch),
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
                self.agents.order(self.now, order, &mut reports);
                self.tell(Message::Agents(reports));
            }
        }
    }

    fn says(&mut self, said: Value) {
        self.fake.says(said);
        let mut reports = Vec::new();
        while let Ok(heard) = self.hears.try_recv() {
            self.agents.take(self.now, heard, &mut reports);
        }
        self.tell(Message::Agents(reports));
    }

    /// Takes in what comes of the file of a session.
    fn reads(&mut self) {
        let heard = self.hears.blocking_recv().expect("it tells of it");
        let mut reports = Vec::new();
        self.agents.take(self.now, heard, &mut reports);
        self.tell(Message::Agents(reports));
    }

    /// The rows of the thread, and what each says it took.
    fn rows(&self, thread: ThreadId) -> Vec<Row> {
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

/// What a session came to.
pub(crate) struct Replayed {
    /// The rows as they were while it went on, and after a restart.
    pub(crate) live: Vec<Row>,
    pub(crate) past: Vec<Row>,
    /// What is in the message box at its end.
    pub(crate) typed: String,
}

impl Replayed {
    /// There are the same rows and figures after a restart.
    pub(crate) fn is_kept(&self) {
        for (live, past) in self.live.iter().zip(&self.past) {
            assert!(is_same(live, past), "\n{live:?}\n{past:?}");
        }
        assert_eq!(self.live.len(), self.past.len());
    }

    pub(crate) fn has(&self, row: &str) -> bool {
        self.live.iter().any(|(says, _)| says.contains(row))
    }
}

/// Whether a row is after a restart as it was. Of what was said as the user
/// stopped it, a past has the last words too.
fn is_same(live: &Row, past: &Row) -> bool {
    let said = |row: &Row| ["said ", "thought "].iter().any(|of| row.0.starts_with(of));
    let cut_off = said(live) && past.0.starts_with(&live.0);
    (live.0 == past.0 || cut_off) && (live.1 - past.1).abs() <= NEAR
}

pub(crate) fn replay(agent: Agent, session: &str) -> Replayed {
    let lines = session.lines();
    let lines: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let epoch = lines[0]["at"].as_i64().unwrap();
    let mut app = App::new(agent, &Work::default(), epoch);
    app.model.projects = vec![Project::new(ProjectId(0), "/home/me/app".to_owned())];
    app.tell(Message::Threads(ThreadMessage::Started {
        window: WindowId::MAIN,
        profile: None,
        project: None,
    }));
    let thread = select::current(&app.model, WindowId::MAIN).unwrap();
    // The app starts the agent as the first message is sent: what that said
    // before comes then.
    let mut early = Some(Vec::new());
    // The prompts the app sent, and what they are called here by what they
    // were.
    let mut prompts = VecDeque::new();
    let mut ids: HashMap<&str, String> = HashMap::new();
    for line in &lines[..lines.len() - 1] {
        app.now = line["at"].as_i64().unwrap() - epoch;
        let (sent, user) = (&line["sent"], &line["user"]);
        let says = [&user["prompt"], &user["steer"], &sent["message"]];
        if let Some(text) = says.iter().find_map(|says| says.as_str()) {
            let draft = Draft {
                text: text.to_owned(),
                ..Draft::default()
            };
            app.tell(Message::Threads(ThreadMessage::Prompted(thread, draft)));
            for said in early.take().into_iter().flatten() {
                app.says(said);
            }
        } else if user["stop"] == true || sent["type"] == "abort" {
            app.tell(Message::Threads(ThreadMessage::Stopped(thread)));
        } else if let Some(text) = user["take_back"].as_str() {
            let mut steered = app.model.threads[&thread].steered.iter();
            let steered = steered.find(|of| of.message.draft.text == text);
            let number = steered.expect("it is on its way").message.id;
            app.tell(Message::Threads(ThreadMessage::TakenBack(thread, number)));
        }
        let said = &line["said"];
        if let Some(early) = &mut early {
            early.push(said.clone());
        } else if !said.is_null() {
            let mut said = said.clone();
            let id = said["id"].as_str().unwrap_or_default();
            let (before, id) = id.rsplit_once(' ').unwrap_or(("", id));
            let (id, after) = id.split_once('-').unwrap_or((id, ""));
            if let Some(id) = ids.get(id) {
                let id = [before, id].join(" ");
                said["id"] = [id.trim(), after].join("-").trim_matches('-').into();
            }
            app.says(said);
        }
        if early.is_none() {
            prompts.extend(app.fake.told().into_iter().filter_map(|line| match line {
                Line::Prompt { id, .. } => Some(id),
                Line::Json(_) => None,
            }));
        }
        for told in [sent, &line["told"]] {
            if told["type"] == "prompt" {
                let id = prompts.pop_front().expect("the app sent it too");
                ids.insert(told["id"].as_str().unwrap(), id);
            }
        }
    }
    assert!(!app.model.threads[&thread].status.in_turn());
    let live = app.rows(thread);
    let typed = select::unsent(&app.model, thread);

    let kept = serde_json::to_string(&app.model.work(epoch)).unwrap();
    let mut app = App::new(agent, &serde_json::from_str(&kept).unwrap(), epoch);
    app.tell(Message::Threads(ThreadMessage::Shown(thread)));
    app.reads();
    assert!(app.fake.args().contains("--session-id"));
    let state = lines.iter().find(|line| line["said"]["id"] == "state");
    let state = &state.unwrap()["said"];
    app.says(state.clone());
    let answer = &lines.last().unwrap()["said"];
    app.says(answer.clone());
    assert_eq!(app.model.threads[&thread].known, Known::Whole);
    let past = app.rows(thread);

    let session = state["data"]["sessionId"].as_str().unwrap();
    let text = kept::file_of(&answer["data"], session, "/home/me/app");
    let file = format!("--app--/2026_{session}.jsonl");
    let folder = Folder::new(&format!("replayed-{session}"), &[(&file, &text)]);
    let mut app = App::new(agent, &serde_json::from_str(&kept).unwrap(), epoch);
    *app.fake.sessions.lock().unwrap() = folder.to_path_buf();
    app.tell(Message::Threads(ThreadMessage::Shown(thread)));
    app.reads();
    assert_eq!(app.rows(thread), past, "the file tells the same");
    Replayed { live, past, typed }
}

/// The same of what is asked about a thread on its side (`ask`); the last
/// line has what was kept of that. The ids are those that the app gives.
pub(crate) fn replay_side(session: &str) -> Replayed {
    let lines = session.lines();
    let lines: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let epoch = lines[0]["at"].as_i64().unwrap();
    let mut app = App::new(Agent::Omp, &Work::default(), epoch);
    app.model.projects = vec![Project::new(ProjectId(0), "/home/me/app".to_owned())];
    app.tell(Message::Threads(ThreadMessage::Started {
        window: WindowId::MAIN,
        profile: None,
        project: None,
    }));
    let thread = select::current(&app.model, WindowId::MAIN).unwrap();
    let side = |app: &App| side_questions::of(&app.model, thread);
    let mut prompt = None;
    let mut early = Some(Vec::new());
    for line in &lines[..lines.len() - 1] {
        app.now = line["at"].as_i64().unwrap() - epoch;
        let user = &line["user"];
        if let Some(text) = user["prompt"].as_str().or(user["ask"].as_str()) {
            if user["ask"].is_string() && side(&app).is_none() {
                app.tell(Message::Threads(ThreadMessage::AskOnSide(thread)));
            }
            let to = if user["ask"].is_string() {
                side(&app).unwrap()
            } else {
                thread
            };
            let draft = Draft {
                text: text.to_owned(),
                ..Draft::default()
            };
            app.tell(Message::Threads(ThreadMessage::Prompted(to, draft)));
            for said in early.take().into_iter().flatten() {
                app.says(said);
            }
        } else if user["stop"] == true {
            let side = side(&app).unwrap();
            app.tell(Message::Threads(ThreadMessage::Stopped(side)));
        }
        let mut said = line["said"].clone();
        if said["id"] == "P1" {
            let told = app.fake.told();
            let sent = told.into_iter().find_map(|line| match line {
                Line::Prompt { id, .. } => Some(id),
                Line::Json(_) => None,
            });
            prompt = prompt.or(sent);
            said["id"] = prompt.clone().unwrap().into();
        }
        if let Some(early) = &mut early {
            early.push(said);
        } else if !said.is_null() {
            app.says(said);
        }
    }
    let side = side(&app).unwrap();
    assert!(!app.model.threads[&thread].status.in_turn());
    assert!(!app.model.threads[&side].status.in_turn());
    assert!(
        !app.rows(thread)
            .iter()
            .any(|(row, _)| row.contains("ships"))
    );
    let live = app.rows(side);
    let typed = select::unsent(&app.model, side);

    let kept = serde_json::to_string(&app.model.work(epoch)).unwrap();
    let mut app = App::new(Agent::Omp, &serde_json::from_str(&kept).unwrap(), epoch);
    app.tell(Message::Threads(ThreadMessage::Shown(side)));
    let state = lines.iter().find(|line| line["said"]["id"] == "state");
    app.says(state.unwrap()["said"].clone());
    app.says(lines.last().unwrap()["said"].clone());
    assert_eq!(app.model.threads[&side].known, Known::Whole);
    Replayed {
        live,
        past: app.rows(side),
        typed,
    }
}

/// What came of looking at a session as far as some of its lines.
#[derive(Debug, Default)]
pub(crate) struct Anew {
    /// How many lines it was looked at as far as.
    pub(crate) checked: usize,
    /// Those as far as which only the agent could tell.
    pub(crate) asked: usize,
    /// Those after which something is not as after a start of the app, and what.
    pub(crate) differs: Vec<(usize, &'static str)>,
}

/// Looks at the thread of a session, kept as `text`, as far as each of the
/// `lines`, has the rest of it there and types a letter. It is to be the same
/// thread then as where the app is started anew before that letter.
pub(crate) fn go_on_from(
    agent: Agent,
    (session, folder): (&str, &str),
    text: &str,
    lines: impl IntoIterator<Item = usize>,
) -> Anew {
    let within = Folder::new(&format!("anew-{session}"), &[]);
    let file = within.join(format!("-app/2026_{session}.jsonl"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let thread = ThreadId(1);
    // Each time a second later: a clock may not go on between two writes.
    let written = std::cell::Cell::new(std::time::UNIX_EPOCH);
    let has = |text: &str| {
        std::fs::write(&file, text).unwrap();
        written.set(written.get() + std::time::Duration::from_secs(1));
        let file = std::fs::File::options().write(true).open(&file);
        file.unwrap().set_modified(written.get()).unwrap();
    };
    let start = |work: &str| {
        let mut app = App::new(agent, &serde_json::from_str(work).unwrap(), 0);
        *app.fake.sessions.lock().unwrap() = within.to_path_buf();
        app.tell(Message::Threads(ThreadMessage::Shown(thread)));
        app.reads();
        app
    };
    let type_letter = |app: &mut App| {
        let letter = ThreadMessage::DraftChanged(thread, "l".to_owned());
        app.tell(Message::Threads(letter));
        app.reads();
        if app.model.threads[&thread].known != Known::Whole {
            app.reads();
        }
        assert_eq!(app.fake.started(), 1);
    };
    let work = serde_json::json!({
        "projects": [{ "id": 0, "folder": folder }],
        "threads": [{
            "id": 1, "title": "Kept", "project": 0, "profile": 0, "agent": agent,
            "model": "acme/one", "effort": "low", "permission": "full",
            "session": session, "changed_at": 0, "archived": false,
        }],
        "next_thread": 9,
    });
    let work = work.to_string();
    let ends: Vec<usize> = text.match_indices('\n').map(|(at, _)| at + 1).collect();
    let mut anew = Anew::default();
    for line in lines {
        has(&text[..ends[line]]);
        let mut app = start(&work);
        if app.fake.started() > 0 {
            anew.asked += 1;
            continue;
        }
        anew.checked += 1;
        let drawn = app.model.threads[&thread].conversation.len() as u32;
        for id in (0..drawn).step_by(2).map(EntryId) {
            app.tell(Message::Chat(ChatMessage::Flipped(thread, id)));
        }
        let row = Place::Entry(EntryId(drawn / 2));
        let scroll = Scroll::At { row, offset: 3.0 };
        app.tell(Message::Chat(ChatMessage::Scrolled(thread, scroll)));
        has(text);
        let mut later = start(&serde_json::to_string(&app.model.work(0)).unwrap());
        app.model.take_touched();
        type_letter(&mut app);
        type_letter(&mut later);
        let told = app.model.whole(thread).into_iter();
        let told = told.zip(later.model.whole(thread));
        let others = told.filter(|(now, later)| now != later);
        anew.differs
            .extend(others.map(|((what, _), _)| (line, what)));
        // Whoever shows one that is another now is to hear of it.
        let touched = app.model.take_touched();
        let hears = |id| touched.contains(&(thread, EntryId(id)));
        if line + 1 < ends.len() && !(0..drawn).all(hears) {
            anew.differs.push((line, "what is drawn"));
        }
    }
    anew
}
