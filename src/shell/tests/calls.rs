//! The app as the `618code` command asks it for something.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::agents::{AUDIO, chunk, result};
use super::{count, seconds, start_on};
use crate::agent::ThreadId;
use crate::instance::said::{Answer, One, Outcome, Refusal, Request, Sent, State, Went, Why};
use crate::instance::{Asker, Call};
use crate::omp::process::Line;
use crate::testing::Fake;

/// "How does the audio thread work?", at rest.
const RESTING: u32 = 11;

struct Asking {
    app: Headless,
    fake: Arc<Fake>,
    calls: UnboundedSender<Call>,
}

impl Asking {
    fn new() -> Self {
        let (calls, hears) = unbounded_channel();
        let fake = Arc::<Fake>::default();
        *fake.calls.lock().unwrap() = Some(hears);
        let app = start_on(MemoryStorage::new(None), fake.clone(), false);
        Self { app, fake, calls }
    }

    fn ask(&mut self, request: Request, from: Asker) -> Receiver<Answer> {
        let (call, answered) = Call::new(request, from, || false);
        assert!(self.calls.send(call).is_ok());
        seconds(&mut self.app, 1);
        answered
    }

    fn send(&mut self, text: &str) -> Result<Sent, Refusal> {
        let request = Request::Send {
            thread: AUDIO.to_owned(),
            text: text.to_owned(),
            way: None,
        };
        self.ask(request, Asker::User).try_recv().unwrap().read()
    }

    fn wait(&mut self) -> Receiver<Answer> {
        self.ask(Request::Wait { thread: RESTING }, Asker::User)
    }

    /// The process of the thread is there, and was given a message.
    fn prompt(&mut self) -> String {
        self.fake.is_ready("anthropic/opus");
        seconds(&mut self.app, 1);
        Fake::prompt(&self.fake.told()).expect("it was prompted")
    }
}

fn ended(waits: &Receiver<Answer>) -> One {
    waits.try_recv().expect("it is over").read().unwrap()
}

#[test]
fn who_waits_hears_of_the_end_of_all_that_was_sent_and_not_before() {
    let mut asking = Asking::new();
    // At rest, it is over at once.
    let rests = ended(&asking.wait());
    assert_eq!(rests.thread.outcome, Some(Outcome::Finished));

    assert_eq!(asking.send("One").unwrap().went, Went::Now);
    asking.prompt();
    let waits = [asking.wait(), asking.wait()];
    asking.fake.says(json!({ "type": "agent_start" }));
    let sent = asking.send("Two").unwrap();
    assert_eq!((sent.went, sent.thread.queued), (Went::Steer, 1));
    let steers = asking.fake.told().into_iter().find_map(|line| match line {
        Line::Prompt { id, steers, .. } => steers.then_some(id),
        Line::Json(_) => None,
    });
    assert!(steers.is_some());
    asking.fake.says(chunk("It is **done**."));
    seconds(&mut asking.app, 1);
    assert!(waits.iter().all(|waits| waits.try_recv().is_err()));

    asking.fake.is_gone(0, "It broke");
    seconds(&mut asking.app, 1);
    for waits in &waits {
        let One { thread, said } = ended(waits);
        assert_eq!(thread.state, State::Idle);
        assert_eq!(thread.outcome, Some(Outcome::Failed));
        assert_eq!(said.as_deref(), Some("It is **done**."));
    }
}

#[test]
fn who_waits_hears_that_the_user_is_needed_and_a_message_is_no_answer() {
    let mut asking = Asking::new();
    asking.send("Run it").unwrap();
    let prompt = asking.prompt();
    let waits = asking.wait();
    asking.fake.says(json!({
        "type": "extension_ui_request", "id": "r1", "method": "select", "approval": true,
        "title": "Allow tool: bash\nCommand: make all", "toolCallId": "c1",
        "options": ["Approve", "Approve bash for this session", "Deny"],
    }));
    seconds(&mut asking.app, 1);
    let needs = ended(&waits).thread;
    assert_eq!(needs.state, State::NeedsApproval);
    assert_eq!(needs.doing, "Wants to run make all");
    asking.fake.told();
    assert_eq!(asking.send("Approve").unwrap_err().why, Why::NeedsUser);
    assert!(asking.fake.told().is_empty());
    asking.app.press(&format!("label:{AUDIO}")).unwrap();
    asking.app.press("label:Allow once").unwrap();
    asking.fake.says(result(&prompt));
    seconds(&mut asking.app, 1);
    let done = ended(&asking.wait()).thread;
    assert_eq!(done.outcome, Some(Outcome::Finished));
}

#[test]
fn an_agent_does_not_wait_for_itself_and_who_gave_up_sends_nothing() {
    let mut asking = Asking::new();
    let own = Asker::Agent(ThreadId(RESTING));
    let itself = asking.ask(Request::Wait { thread: RESTING }, own);
    let refused = itself.try_recv().unwrap().read::<One>().unwrap_err();
    assert_eq!(refused.why, Why::OwnThread);

    let request = Request::Send {
        thread: AUDIO.to_owned(),
        text: "Go on".to_owned(),
        way: None,
    };
    let (late, answered) = Call::new(request, Asker::User, || true);
    assert!(asking.calls.send(late).is_ok());
    seconds(&mut asking.app, 1);
    assert!(answered.try_recv().is_err());
    assert_eq!(asking.fake.started(), 0);

    // Nor is one that left while it waited kept.
    asking.send("Go on").unwrap();
    asking.prompt();
    let left = Arc::new(AtomicBool::new(false));
    let (gone, answered) = Call::new(Request::Wait { thread: RESTING }, Asker::User, {
        let left = left.clone();
        move || left.load(Ordering::Relaxed)
    });
    assert!(asking.calls.send(gone).is_ok());
    seconds(&mut asking.app, 1);
    left.store(true, Ordering::Relaxed);
    asking.send("And this").unwrap();
    // It goes on, so nothing else would have ended the wait.
    answered.try_iter().for_each(drop);
    assert!(matches!(
        answered.try_recv(),
        Err(TryRecvError::Disconnected)
    ));
}

#[test]
fn a_thread_that_is_opened_brings_its_window_back() {
    let mut asking = Asking::new();
    asking.app.press_window_close("main").unwrap();
    assert!(asking.app.window_ids().unwrap().is_empty());
    let thread = Some("how does".to_owned());
    let opened = asking.ask(Request::Open { thread }, Asker::User);
    assert_eq!(ended(&opened).thread.id, RESTING);
    assert_eq!(asking.app.window_ids().unwrap(), ["main"]);
    let tab = format!("role:tab >> text:{AUDIO}");
    asking.app.wait_for(&tab).unwrap();
    assert_eq!(count(&asking.app, &tab), 1);
}

#[test]
fn only_the_user_brings_the_app_in_front() {
    let mut asking = Asking::new();
    asking.app.press_window_close("main").unwrap();
    for from in [Asker::Agent(ThreadId(1)), Asker::Unknown] {
        for thread in [None, Some(AUDIO.to_owned())] {
            let answered = asking.ask(Request::Open { thread }, from);
            let refused = answered.try_recv().unwrap().read::<Option<One>>();
            assert_eq!(refused.unwrap_err().why, Why::OnlyUser);
            assert!(asking.app.window_ids().unwrap().is_empty());
        }
    }
}

#[test]
fn who_waits_waits_for_the_subagents_and_for_what_they_wake() {
    let mut asking = Asking::new();
    asking.send("Hand it on").unwrap();
    let prompt = asking.prompt();
    let subagent = |status: &str| {
        json!({ "type": "subagent_lifecycle", "payload": {
            "id": "Look", "agent": "explore", "description": "Look",
            "status": status, "index": 0,
        }})
    };
    let waits = asking.wait();
    asking.fake.says(subagent("started"));
    asking.fake.says(chunk("It looks."));
    asking.fake.says(result(&prompt));
    seconds(&mut asking.app, 60);
    let status = |asking: &mut Asking| {
        let thread = Some(AUDIO.to_owned());
        ended(&asking.ask(Request::Status { thread }, Asker::User)).thread
    };
    let works = status(&mut asking);
    assert_eq!((works.state, works.subagents), (State::Subagents, 1));
    assert_eq!(works.outcome, None);
    assert!(waits.try_recv().is_err());

    // The agent is given what came of it a moment later.
    asking.fake.says(subagent("completed"));
    seconds(&mut asking.app, 1);
    assert_eq!(status(&mut asking).state, State::Subagents);
    assert!(waits.try_recv().is_err());
    asking.fake.says(json!({ "type": "agent_start" }));
    asking.fake.says(chunk("It is there."));
    seconds(&mut asking.app, 10);
    assert!(waits.try_recv().is_err());
    asking.fake.says(json!({ "type": "agent_end" }));
    seconds(&mut asking.app, 5);
    let done = ended(&waits);
    assert_eq!(done.thread.outcome, Some(Outcome::Finished));
    assert_eq!(done.said.as_deref(), Some("It is there."));
}

#[test]
fn a_subagent_that_wakes_nobody_ends_the_wait_a_little_later() {
    let mut asking = Asking::new();
    asking.send("Hand it on").unwrap();
    let prompt = asking.prompt();
    let waits = asking.wait();
    for status in ["started", "completed"] {
        asking
            .fake
            .says(json!({ "type": "subagent_lifecycle", "payload": {
                "id": "Look", "agent": "explore", "description": "Look",
                "status": status, "index": 0,
            }}));
    }
    asking.fake.says(result(&prompt));
    seconds(&mut asking.app, 1);
    assert!(waits.try_recv().is_err());
    // Nothing changes meanwhile that would have it looked at.
    seconds(&mut asking.app, 3);
    assert_eq!(ended(&waits).thread.outcome, Some(Outcome::Finished));
}
