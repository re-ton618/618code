//! What becomes of a message for the turn that runs, where a whole session
//! ([`super::replayed`]) does not come to it. The frames are as OMP sent them.

use serde_json::{Value, json};

use super::*;
use crate::agent::SteerId;

const ONE: SteerId = SteerId(1);
const TWO: SteerId = SteerId(2);
const CAP: &str = "Cost cap reached: this session spent $0.0048 of its $0.0002 cap \
                   (--max-cost / session.maxCost), so the next model request was not sent.";

impl Bench {
    fn steer(&mut self, message: SteerId, text: &str) -> Vec<Event> {
        self.order(Command::Steer {
            message,
            text: text.to_owned().into(),
            files: Vec::new(),
        })
    }

    /// The ids of the prompts it was told that steer.
    fn steers(&self) -> Vec<String> {
        let told = self.fake.told().into_iter();
        let ids = told.filter_map(|line| match line {
            Line::Prompt { id, steers, .. } => steers.then_some(id),
            Line::Json(_) => None,
        });
        ids.collect()
    }

    fn all(&mut self, said: impl IntoIterator<Item = Value>) -> Vec<Event> {
        said.into_iter().flat_map(|said| self.says(said)).collect()
    }
}

/// A turn into which "One" and "Two" are on their way, and the ids of the
/// prompts of all three.
fn steered() -> (Bench, [String; 3]) {
    let (mut bench, prompt) = Bench::prompted(setup());
    bench.all([json!({ "type": "agent_start" }), user("Go", false)]);
    bench.steer(ONE, "One");
    bench.steer(TWO, "Two");
    let ids = bench.steers();
    let [one, two] = <[String; 2]>::try_from(ids).unwrap();
    for id in [&one, &two] {
        let taken = json!({ "id": id, "type": "response", "command": "prompt", "success": true });
        assert!(bench.says(taken).is_empty());
    }
    (bench, [prompt, one, two])
}

fn user(text: &str, steering: bool) -> Value {
    let mut message = json!({
        "role": "user", "content": [{ "type": "text", "text": text }],
        "attribution": "user", "timestamp": 1_798_160_508_782_i64,
    });
    if steering {
        message["steering"] = true.into();
    }
    json!({ "type": "message_end", "message": message })
}

fn failed(id: &str, why: &str) -> Value {
    json!({
        "type": "prompt_result", "id": id, "agentInvoked": true, "status": "error",
        "sessionSettled": false, "error": { "message": why, "retryable": false },
    })
}

fn failure(why: &str) -> Event {
    Event::TurnEnded(TurnOutcome::Failed(why.to_owned().into()))
}

#[test]
fn it_goes_out_after_the_message_that_begins_the_turn() {
    let mut bench = Bench::new();
    bench.prompt(setup());
    assert!(bench.steer(ONE, "One").is_empty());
    bench.told();
    bench.fake.is_ready("acme/one");
    bench.events();
    let told = bench.fake.told();
    let sent = told.iter().map(|line| match line {
        Line::Prompt { text, steers, .. } => (text.as_str(), *steers),
        Line::Json(line) => panic!("{line}"),
    });
    let sent: Vec<_> = sent.collect();
    assert_eq!(sent, [("Go", false), ("One", true)]);

    // One that never went out needs nobody to be asked.
    let mut bench = Bench::new();
    bench.prompt(setup());
    bench.steer(ONE, "One");
    let stopped = [
        Event::NotSteered(ONE),
        Event::TurnEnded(TurnOutcome::Stopped),
    ];
    assert_eq!(bench.order(Command::Stop), stopped);
    // At rest there is no turn for it.
    assert_eq!(bench.steer(TWO, "Two"), [Event::NotSteered(TWO)]);
}

#[test]
fn a_turn_that_fails_goes_on_with_what_is_on_its_way() {
    let why = "401 The API key you provided is invalid.";
    let (mut bench, [prompt, one, two]) = steered();
    let error = json!({ "role": "assistant", "stopReason": "error", "errorMessage": why });
    let end = json!({ "type": "agent_end", "yielded": true, "messages": [error] });
    let events = bench.all([
        json!({ "type": "message_end", "message": error }),
        end.clone(),
        json!({ "type": "agent_start" }),
        failed(&prompt, why),
        failed(&one, why),
        user("One", true),
        json!({ "type": "message_end", "message": error }),
        end.clone(),
        json!({ "type": "agent_start" }),
        failed(&two, why),
        user("Two", true),
        json!({ "type": "message_end", "message": error }),
    ]);
    assert_eq!(events, [Event::Steered(ONE), Event::Steered(TWO)]);
    assert_eq!(bench.says(end), [failure(why)]);
}

#[test]
fn one_that_is_refused_after_it_was_taken_in_is_in_the_conversation() {
    // Both are told to be over before the second one is told of.
    let (mut bench, [prompt, one, two]) = steered();
    let notice = json!({ "type": "notice", "level": "error", "message": CAP });
    let events = bench.all([
        user("One", true),
        notice.clone(),
        json!({ "type": "agent_end", "yielded": true, "isTerminal": false, "messages": [] }),
        json!({ "type": "agent_start" }),
        failed(&prompt, CAP),
        failed(&one, CAP),
        failed(&two, CAP),
        notice,
        user("Two", true),
        json!({ "type": "agent_end", "yielded": true, "messages": [user("Two", true)["message"]] }),
    ]);
    let told = [Event::Steered(ONE), Event::Steered(TWO), failure(CAP)];
    assert_eq!(events, told);

    // One that OMP says is over, and has nowhere, never was in it.
    let (mut bench, [prompt, one, two]) = steered();
    bench.all([user("One", true), failed(&prompt, CAP), failed(&one, CAP)]);
    assert!(bench.says(failed(&two, CAP)).is_empty());
    let state = |waits: &[&str]| {
        json!({
            "id": "steers", "type": "response", "command": "get_state", "success": true,
            "data": { "queuedMessages": { "steering": waits, "followUp": [] } },
        })
    };
    assert!(bench.says(state(&["Two"])).is_empty());
    let told = [Event::NotSteered(TWO), failure(CAP)];
    assert_eq!(bench.says(state(&[])), told);
}

#[test]
fn one_that_is_taken_back_as_omp_took_it_is_in_the_turn() {
    let (mut bench, [_, one, two]) = steered();
    bench.order(Command::TakeBack(ONE));
    bench.order(Command::TakeBack(TWO));
    let back = bench.told();
    assert_eq!(back, ["remove_queued_message"; 2]);
    let removed = |id: &str, removed: bool| {
        json!({
            "id": format!("take-back {id}"), "type": "response",
            "command": "remove_queued_message", "success": true, "data": { "removed": removed },
        })
    };
    assert!(bench.says(removed(&one, false)).is_empty());
    assert_eq!(bench.says(removed(&two, true)), [Event::NotSteered(TWO)]);
    let over = json!({ "type": "prompt_result", "id": two, "status": "aborted" });
    let events = bench.all([over, user("One", true)]);
    assert_eq!(events, [Event::Steered(ONE)]);
}

#[test]
fn a_second_stop_and_a_process_that_goes_end_it_at_once() {
    let (mut bench, _) = steered();
    assert!(bench.order(Command::Stop).is_empty());
    assert_eq!(bench.told(), ["abort_and_restore_queue"]);
    // The app gave it up: what it still says is of no turn.
    assert!(bench.order(Command::Stop).is_empty());
    assert!(bench.says(user("One", true)).is_empty());
    bench.prompt(setup());
    assert!(bench.told().is_empty());
    assert!(bench.answers("stop").is_empty());
    assert_eq!(bench.told(), ["prompt"]);

    let (mut bench, _) = steered();
    bench.fake.is_gone(0, "It broke");
    let given_back = [ONE, TWO].map(Event::NotSteered);
    let told: Vec<_> = given_back
        .into_iter()
        .chain([failure("It broke")])
        .collect();
    assert_eq!(bench.events(), told);
}

#[test]
fn of_two_that_say_the_same_the_one_with_these_files_is_taken_back() {
    let (mut bench, _) = Bench::prompted(setup());
    bench.all([json!({ "type": "agent_start" }), user("Go", false)]);
    for (message, file) in [(ONE, "/tmp/a.log"), (TWO, "/tmp/b.log")] {
        bench.order(Command::Steer {
            message,
            text: "Look".into(),
            files: vec![file.into()],
        });
    }
    let ids = bench.steers();
    for id in &ids {
        let taken = json!({ "id": id, "type": "response", "command": "prompt", "success": true });
        bench.says(taken);
    }
    bench.order(Command::TakeBack(TWO));
    let events = bench.all([
        json!({
            "id": format!("take-back {}", ids[1]), "type": "response",
            "command": "remove_queued_message", "success": true, "data": { "removed": true },
        }),
        json!({
            "type": "prompt_result", "id": ids[1], "agentInvoked": true, "status": "aborted",
            "sessionSettled": false,
        }),
        user("Look\n\nAttached files:\n- /tmp/a.log", true),
    ]);
    assert_eq!(events, [Event::NotSteered(TWO), Event::Steered(ONE)]);
}
