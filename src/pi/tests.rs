//! What the adapter tells its processes and what it makes of what they say,
//! which is as Pi 1.10 and 1.11 say it.

mod extensions;
mod files;
mod kept;
mod replayed;
mod sessions;
mod steering;

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::commands::REFUSED;
use super::messages::plain;
use super::{Pi, RESTS, offers};
use crate::agent::{
    Agent, Command, Effort, Event, Limits, Order, Permission, Question, Report, Spent, ThreadId,
    TurnOutcome, TurnSetup,
};
use crate::agents::Heard;
use crate::omp::process::Line;
use crate::testing::Fake;

const THREAD: ThreadId = ThreadId(1);
const FOLDER: &str = "/home/me/app";

struct Bench {
    pi: Pi,
    fake: Arc<Fake>,
    hears: UnboundedReceiver<Heard>,
    now: i64,
}

fn setup() -> TurnSetup {
    TurnSetup {
        agent: Agent::Pi,
        folder: FOLDER.into(),
        session: None,
        model: "acme/one".into(),
        effort: Effort::High,
        permission: Permission::Full,
        limits: Limits::default(),
        trust: None,
    }
}

impl Bench {
    fn new() -> Self {
        let fake = Arc::new(Fake::default());
        let (heard, hears) = unbounded_channel();
        Self {
            pi: Pi::new(fake.clone(), heard, 0),
            fake,
            hears,
            now: 1_000,
        }
    }

    /// One whose process is ready and knows a command of an extension, and
    /// was sent `text`; and the id of that prompt.
    fn sent(text: &str) -> (Self, String) {
        let mut bench = Self::new();
        bench.prompt(text, setup());
        let commands = json!({ "commands": [
            { "name": "askme", "description": "Ask", "source": "extension" },
        ] });
        bench.fake.says(json!({
            "type": "response", "id": "commands", "success": true, "data": commands,
        }));
        bench.fake.is_ready("acme/one");
        bench.events();
        let id = Fake::prompt(&bench.fake.told()).expect("it is prompted");
        (bench, id)
    }

    /// The same, once Pi has taken it and works on it.
    fn working() -> Self {
        let (mut bench, id) = Self::sent("Go");
        bench.answers(&id, "started");
        bench.says(json!({ "type": "agent_start" }));
        bench
    }

    fn order(&mut self, command: Command) -> Vec<Event> {
        let mut reports = Vec::new();
        let order = Order {
            thread: THREAD,
            command,
        };
        self.pi.order(self.now, order, &mut reports);
        events(reports)
    }

    fn prompt(&mut self, text: &str, setup: TurnSetup) -> Vec<Event> {
        self.order(Command::Prompt {
            text: text.to_owned().into(),
            files: Vec::new(),
            setup,
        })
    }

    /// What the adapter makes of all that was said.
    fn events(&mut self) -> Vec<Event> {
        let mut reports = Vec::new();
        while let Ok(heard) = self.hears.try_recv() {
            self.pi.take(self.now, heard, &mut reports);
        }
        events(reports)
    }

    fn says(&mut self, said: Value) -> Vec<Event> {
        self.fake.says(said);
        self.events()
    }

    fn answers(&mut self, id: &str, disposition: &str) -> Vec<Event> {
        self.says(json!({
            "id": id, "type": "response", "command": "prompt", "success": true,
            "data": { "disposition": disposition },
        }))
    }

    fn settles(&mut self) -> Vec<Event> {
        self.says(json!({ "type": "agent_settled", "aborted": false }))
    }

    /// What the last process was told since this was last asked, in short.
    fn told(&self) -> Vec<String> {
        let told = self.fake.told();
        let kinds = told.iter().map(|line| match line {
            Line::Prompt { text, .. } => format!("prompt {text}"),
            Line::Json(line) => line["type"].as_str().unwrap_or_default().to_owned(),
        });
        kinds.collect()
    }
}

fn events(reports: Vec<Report>) -> Vec<Event> {
    reports.into_iter().map(|report| report.event).collect()
}

fn ended(outcome: TurnOutcome) -> Vec<Event> {
    vec![Event::TurnEnded(outcome)]
}

fn failed(why: &'static str) -> Vec<Event> {
    ended(TurnOutcome::Failed(why.into()))
}

fn not_taken(why: &'static str) -> Vec<Event> {
    [vec![Event::NotTaken], failed(why)].concat()
}

fn asked(events: Vec<Event>) -> Question {
    match <[Event; 1]>::try_from(events) {
        Ok([Event::QuestionAsked(question)]) => question,
        other => panic!("one question is asked, not {other:?}"),
    }
}

#[test]
fn a_process_begins_with_the_model_and_goes_on_with_the_session() {
    let mut bench = Bench::new();
    bench.prompt("Go", setup());
    assert!(
        bench
            .fake
            .args()
            .starts_with("--mode rpc --model acme/one --thinking high --append-system-prompt ")
    );
    // It is told what to do once it is there.
    assert_eq!(bench.told(), ["get_state", "get_commands"]);

    let mut bench = Bench::new();
    bench.order(Command::Remember(TurnSetup {
        session: Some("s-1".into()),
        model: "".into(),
        ..setup()
    }));
    assert!(
        bench
            .fake
            .args()
            .starts_with("--mode rpc --session-id s-1 --append-system-prompt ")
    );
    bench.fake.is_ready("acme/one");
    let told = bench.events();
    assert!(told.contains(&Event::SessionNamed("s-1".into())));
    assert!(told.contains(&Event::ModelNamed("acme/one".into())));
    assert_eq!(bench.told(), ["get_state", "get_commands", "get_entries"]);
}

#[test]
fn a_name_the_session_was_given_in_a_terminal_is_the_threads_title() {
    for (name, told) in [("Named in a terminal", true), ("", false)] {
        let mut bench = Bench::new();
        bench.order(Command::Remember(setup()));
        let events = bench.says(json!({
            "type": "response", "id": "state", "command": "get_state", "success": true,
            "data": { "sessionId": "s-1", "sessionName": name },
        }));
        assert_eq!(events.contains(&Event::Titled(name.into())), told);
    }
}

#[test]
fn another_model_and_effort_are_set_one_after_the_other_before_the_message() {
    let mut bench = Bench::working();
    bench.settles();
    bench.told();
    let done = |id: &str| json!({ "type": "response", "id": id, "success": true });
    let other = TurnSetup {
        model: "acme/two/fast".into(),
        ..setup()
    };
    bench.prompt("Next", other.clone());
    let set = json!({
        "id": "model", "type": "set_model", "provider": "acme", "modelId": "two/fast",
    });
    assert_eq!(bench.fake.told(), [Line::Json(set)]);
    // The other model may have changed the effort: it is set again.
    bench.says(done("model"));
    assert_eq!(bench.told(), ["set_thinking_level"]);
    bench.says(done("effort"));
    assert_eq!(bench.told(), ["prompt Next"]);

    // One it does not have ends the turn, and the next is set once more.
    let mut bench = Bench::working();
    bench.settles();
    bench.prompt("Next", other.clone());
    let refused = bench.says(json!({
        "type": "response", "id": "model", "success": false, "error": "Model not found: acme/two",
    }));
    assert_eq!(refused, not_taken("Model not found: acme/two"));
    bench.told();
    bench.prompt("Again", other);
    assert_eq!(bench.told(), ["set_model"]);
}

#[test]
fn a_stop_that_comes_before_pi_took_the_message_is_told_again() {
    let (mut bench, id) = Bench::sent("Go");
    bench.order(Command::Stop);
    assert_eq!(bench.told(), ["abort"]);
    bench.prompt("Next", setup());
    // Pi answers that first, as nothing runs yet, and then begins.
    let stopped = json!({ "type": "response", "id": "stop", "command": "abort", "success": true });
    assert_eq!(bench.says(stopped.clone()), []);
    assert!(bench.told().is_empty(), "the next one waits");
    assert_eq!(bench.answers(&id, "started"), []);
    assert_eq!(bench.told(), ["abort"]);
    // Pi has the message, though nothing is told of the turn.
    let named = Event::SessionNamed("s-1".into());
    assert_eq!(bench.says(json!({ "type": "agent_start" })), [named]);
    assert_eq!(
        bench.says(json!({ "type": "agent_settled", "aborted": true })),
        []
    );
    bench.says(stopped);
    assert_eq!(bench.told(), ["prompt Next"]);
}

#[test]
fn a_message_that_was_not_sent_yet_needs_no_stop() {
    let mut bench = Bench::new();
    bench.prompt("Go", setup());
    bench.told();
    bench.order(Command::Stop);
    bench.fake.is_ready("acme/one");
    bench.events();
    assert!(bench.told().is_empty());
}

#[test]
fn a_command_that_never_ends_holds_nothing_back_once_it_is_stopped() {
    let (mut bench, _) = Bench::sent("/askme now");
    bench.order(Command::Stop);
    bench.prompt("Next", setup());
    bench.says(json!({ "type": "response", "id": "stop", "command": "abort", "success": true }));
    assert_eq!(bench.told(), ["abort", "prompt Next"]);
}

#[test]
fn a_command_of_an_extension_asks_answers_and_ends() {
    let (mut bench, id) = Bench::sent("/askme");
    let ask = |id: &str, method: &str, more: Value| {
        let mut ask = json!({ "type": "extension_ui_request", "id": id, "method": method });
        ask.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        ask
    };
    let color = json!({ "title": "Which color?", "options": ["Red", "Blue"] });
    let color = asked(bench.says(ask("a", "select", color)));
    assert_eq!(color.choices, ["Red", "Blue"]);
    let clear = json!({ "title": "Clear it?", "message": "All of it goes." });
    let clear = asked(bench.says(ask("b", "confirm", clear)));
    assert_eq!(clear.text.as_str(), "Clear it?\nAll of it goes.");
    let edit = json!({ "title": "Edit this", "prefill": "one\ntwo" });
    let edit = asked(bench.says(ask("c", "editor", edit)));
    assert_eq!(edit.text.as_str(), "Edit this\none\ntwo");
    bench.told();
    for (question, text) in [(color, "Blue"), (clear, "Yes"), (edit, "x")] {
        bench.order(Command::Reply {
            request: question.request,
            text: text.into(),
        });
    }
    let answer = |id: &str, what: &str, with: Value| {
        Line::Json(json!({ "type": "extension_ui_response", "id": id, what: with }))
    };
    let answers = [
        answer("a", "value", "Blue".into()),
        answer("b", "confirmed", true.into()),
        answer("c", "value", "x".into()),
    ];
    assert_eq!(bench.fake.told(), answers);
    let says = json!({ "message": "Got Blue", "notifyType": "info" });
    let says = bench.says(ask("d", "notify", says));
    assert_eq!(says, [Event::Printed("Got Blue".to_owned())]);

    // It may have had a run begin: that is looked at before it is over.
    assert_eq!(bench.answers(&id, "handled"), []);
    assert_eq!(bench.told(), ["get_state"]);
    let over = bench.says(json!({
        "type": "response", "id": format!("{id}-handled"), "command": "get_state",
        "success": true, "data": {},
    }));
    assert_eq!(over, ended(TurnOutcome::Finished));
}

#[test]
fn what_nobody_can_answer_is_told_so() {
    let ask = json!({
        "type": "extension_ui_request", "id": "a", "method": "confirm", "title": "Sure?",
        "timeout": 5_000,
    });
    let cancelled = json!({ "type": "extension_ui_response", "id": "a", "cancelled": true });
    // As the turn is stopped.
    let mut bench = Bench::working();
    bench.told();
    asked(bench.says(ask.clone()));
    bench.order(Command::Stop);
    let abort = json!({ "id": "stop", "type": "abort" });
    let told = [Line::Json(cancelled.clone()), Line::Json(abort)];
    assert_eq!(bench.fake.told(), told);
    // Between two turns.
    let mut bench = Bench::working();
    bench.settles();
    bench.told();
    assert_eq!(bench.says(ask.clone()), []);
    assert_eq!(bench.fake.told(), [Line::Json(cancelled)]);
    // Pi goes on by itself after a while.
    let mut bench = Bench::working();
    let question = asked(bench.says(ask));
    let mut reports = Vec::new();
    bench.pi.tidy(bench.now + 4_999, &mut reports);
    assert!(reports.is_empty());
    bench.pi.tidy(bench.now + 5_000, &mut reports);
    assert_eq!(events(reports), [Event::Withdrawn(question.request)]);
}

#[test]
fn a_turn_ends_once_pi_tries_no_more() {
    let mut bench = Bench::working();
    let error = |why: &str| {
        json!({ "type": "message_end", "message": {
            "role": "assistant", "content": [], "stopReason": "error", "errorMessage": why,
            "usage": { "input": 0, "output": 0, "totalTokens": 0 },
        } })
    };
    let why = "Connection error.: bad port";
    assert_eq!(bench.says(error(why)), [Event::TextEnded]);
    bench.says(json!({ "type": "agent_end", "willRetry": true }));
    let again = bench.says(json!({ "type": "auto_retry_start", "errorMessage": why }));
    let says = "Trying again: Connection error.: bad port";
    assert_eq!(again, [Event::Doing(says.into())]);
    assert_eq!(bench.says(json!({ "type": "agent_start" })), []);
    bench.says(error(why));
    assert_eq!(bench.settles(), failed("Connection error.: bad port"));
    // Nor is what comes then of that turn: Pi began it by itself.
    let woke = bench.says(json!({ "type": "agent_start" }));
    assert_eq!(woke, [Event::Woke]);
    assert_eq!(bench.settles(), ended(TurnOutcome::Finished));
}

#[test]
fn a_tool_may_end_a_turn() {
    let mut bench = Bench::working();
    bench.says(json!({ "type": "message_end", "message": {
        "role": "assistant", "content": [], "stopReason": "toolUse", "usage": {},
    } }));
    assert_eq!(bench.settles(), ended(TurnOutcome::Finished));
}

#[test]
fn a_session_is_told_of_once_pi_keeps_something_in_it() {
    let mut bench = Bench::new();
    bench.prompt("Go", setup());
    bench.fake.is_ready("acme/one");
    assert_eq!(bench.events(), []);
    let id = Fake::prompt(&bench.fake.told()).expect("it is prompted");
    bench.answers(&id, "started");
    let begins = json!({ "type": "agent_start" });
    let named = Event::SessionNamed("s-1".into());
    assert_eq!(bench.says(begins.clone()), [named]);
    bench.settles();
    assert_eq!(bench.says(begins), [Event::Woke]);

    // Pi was gone before it took anything.
    let mut bench = Bench::new();
    bench.prompt("Go", setup());
    bench.fake.is_gone(0, "Model \"acme/one\" not found");
    assert_eq!(bench.events(), not_taken("Model \"acme/one\" not found"));
}

#[test]
fn what_pi_changed_in_a_message_is_told_and_its_notes_and_files_are_none() {
    let given = |text: &str| {
        let mut bench = Bench::working();
        bench.says(json!({ "type": "message_end", "message": {
            "role": "user", "timestamp": 70, "content": [{ "type": "text", "text": text }],
        } }))
    };
    let note = "[Image: original 3000x3000, displayed at 2000x2000. Multiply coordinates by 1.50 \
                to map to original image.]";
    for same in [
        "Go".to_owned(),
        format!("Go\n\n{note}"),
        format!("Go\n\nAttached files:\n- /tmp/a.txt\n\n{note}\n{note}"),
    ] {
        assert_eq!(given(&same), [], "{same}");
    }
    assert_eq!(given("Do go"), [Event::Reworded { at: 70 }]);
}

#[test]
fn the_effort_is_set_once_the_model_is_known() {
    let mut bench = Bench::new();
    bench.prompt(
        "Go",
        TurnSetup {
            model: "".into(),
            ..setup()
        },
    );
    assert!(
        bench
            .fake
            .args()
            .starts_with("--mode rpc --append-system-prompt ")
    );
    bench.fake.is_ready("acme/one");
    bench.events();
    bench.settles();
    bench.told();
    bench.prompt("Next", setup());
    assert_eq!(bench.told(), ["set_thinking_level"]);
}

#[test]
fn a_failure_is_told_in_a_line_with_what_to_do() {
    let key = "No API key found for openai.\n\nUse /login to log into a provider via OAuth or API \
               key. See:\n  /home/me/docs/providers.md";
    let (mut bench, id) = Bench::sent("Go");
    let refused = bench.says(json!({
        "id": id, "type": "response", "command": "prompt", "success": false, "error": key,
    }));
    let says = "No API key found for openai. Log in with pi in a terminal.";
    assert_eq!(refused, not_taken(says));
    let sent = r#"401: {"message":"The API key you provided is invalid.","param":null}"#;
    assert_eq!(plain(sent), "401: The API key you provided is invalid.");
    assert_eq!(plain("It {broke}\nat 1"), "It {broke}");
    let unknown = "Error: Model \"acme/one\" not found. Use --list-models to see available models.";
    assert_eq!(
        plain(unknown),
        "Model \"acme/one\" not found. Choose another model."
    );
}

#[test]
fn a_process_that_is_gone_ends_what_waits_for_it_and_one_that_rests_goes() {
    let mut bench = Bench::working();
    bench.fake.is_gone(0, "Pi stopped.");
    assert_eq!(bench.events(), failed("Pi stopped."));

    let mut bench = Bench::working();
    bench.pi.tidy(bench.now + 2 * RESTS, &mut Vec::new());
    assert!(!bench.fake.ended(0), "it works");
    bench.settles();
    bench.pi.tidy(bench.now + RESTS - 1, &mut Vec::new());
    assert!(!bench.fake.ended(0));
    bench.pi.tidy(bench.now + RESTS, &mut Vec::new());
    assert!(bench.fake.ended(0));
}

#[test]
fn compact_is_a_command_of_the_protocol_and_the_terminals_own_are_refused() {
    let mut bench = Bench::working();
    bench.settles();
    bench.prompt("/compact Keep the color", setup());
    let told = bench.fake.told();
    let Some(Line::Json(compact)) = told.last() else {
        panic!("it is told to compact, not {told:?}");
    };
    assert_eq!(compact["customInstructions"], "Keep the color");
    let nothing = "Nothing to compact (session too small)";
    bench.says(json!({ "type": "compaction_start", "reason": "manual" }));
    bench.says(json!({
        "type": "compaction_end", "reason": "manual", "aborted": false, "willRetry": false,
        "errorMessage": format!("Compaction failed: {nothing}"),
    }));
    let over = bench.says(json!({
        "id": compact["id"], "type": "response", "command": "compact", "success": false,
        "error": nothing,
    }));
    assert_eq!(over, failed(nothing));

    bench.prompt("/compact", setup());
    let told = bench.fake.told();
    let Some(Line::Json(compact)) = told.last() else {
        panic!("it is told to compact, not {told:?}");
    };
    let made = bench.says(json!({
        "type": "compaction_end", "reason": "manual", "aborted": false, "willRetry": false,
        "result": {
            "summary": "## Goal", "tokensBefore": 4105, "estimatedTokensAfter": 3880,
            "usage": { "input": 939, "output": 616, "cost": { "total": 0.0012 } },
        },
    }));
    // A past does not have how much it was after, but the thread knows.
    assert!(matches!(&made[0], Event::MadeRoom(of) if (of.before, of.after) == (4105, None)));
    assert_eq!(made[1], Event::ContextChanged { used: 3880 });
    assert!(matches!(&made[2], Event::Spent(of) if of.written == 616));
    let over = bench.says(json!({
        "id": compact["id"], "type": "response", "command": "compact", "success": true,
        "data": {},
    }));
    assert_eq!(over, ended(TurnOutcome::Finished));

    let known = json!([
        { "name": "llama", "description": "Manage  models", "source": "extension" },
        { "name": "mcp", "description": "Manage  servers", "source": "extension" },
        { "name": "greet", "source": "prompt" },
        { "name": "skill:tidy", "description": "Tidy", "source": "skill" },
    ]);
    let offered = super::commands::read(&known).offered;
    let names: Vec<_> = offered.iter().map(|of| of.name.as_str()).collect();
    assert_eq!(names, ["compact", "mcp", "greet", "skill:tidy"]);
    assert_eq!(offered[1].about.as_str(), "Manage servers");
    assert!(offered[3].skill && !offered[2].skill);
    assert!(REFUSED.iter().any(|(names, _)| names.contains(&"llama")));
}

#[test]
fn a_catalog_has_the_efforts_each_model_has() {
    let state = json!({
        "model": { "provider": "fireworks", "id": "a/glm" }, "thinkingLevel": "high",
    });
    let model = |id: &str, more: Value| {
        let mut model = json!({
            "provider": "fireworks", "id": id, "name": id, "contextWindow": 1000,
            "reasoning": true,
        });
        let model_of = model.as_object_mut().unwrap();
        model_of.extend(more.as_object().unwrap().clone());
        model
    };
    let levels = json!({ "thinkingLevelMap": {
        "off": null, "minimal": null, "low": "low", "medium": null, "high": "high",
        "xhigh": null, "max": "max",
    } });
    let models = json!([
        model("a/glm", levels),
        model("a/plain", json!({})),
        model("a/quick", json!({ "reasoning": false })),
        model("a/draws", json!({ "type": "image" })),
    ]);
    let fake = Arc::new(Fake::default());
    let version = ("--version".to_owned(), "1.10.0\n".to_owned());
    fake.prints.lock().unwrap().extend([version]);
    let asks = fake.clone();
    let asked = std::thread::spawn(move || offers::catalog(&*asks));
    while fake.started() == 0 {
        std::thread::yield_now();
    }
    for (id, data) in [("state", state), ("models", json!({ "models": models }))] {
        fake.says(json!({ "type": "response", "id": id, "success": true, "data": data }));
    }
    let catalog = asked.join().unwrap().unwrap();
    assert_eq!(fake.args(), "--mode rpc --no-session");
    assert_eq!(catalog.version.as_str(), "1.10.0");
    assert_eq!(
        catalog.default,
        Some(("fireworks/a/glm".into(), Effort::High))
    );
    use Effort::{High, Low, Max, Medium, Minimal, Off};
    let efforts: Vec<_> = catalog.models.iter().map(|of| &of.efforts[..]).collect();
    let all: [&[Effort]; 3] = [
        &[Low, High, Max],
        &[Off, Minimal, Low, Medium, High],
        &[Off],
    ];
    assert_eq!(efforts, all);
}
