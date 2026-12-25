//! The titles OMP writes, as 19.8.14 tells of them.

use serde_json::{Value, json};

use super::{Bench, result, setup};
use crate::agent::{Command, Event, SideOrder, TurnOutcome};
use crate::omp::process::Line;
use crate::omp::titles::{self, Wanted};
use crate::testing::{Fake, Folder};

const NONE: &str = "Could not generate a session title. Use /rename <title> to set one.";

fn renamed(title: &str) -> Value {
    json!({ "type": "session_info_update", "title": title, "sessionId": "s-1" })
}

fn output(text: &str) -> Value {
    json!({ "type": "command_output", "text": text })
}

fn done(id: &str) -> Value {
    json!({
        "id": id, "type": "response", "command": "prompt", "success": true,
        "data": { "agentInvoked": false },
    })
}

fn asked() -> Line {
    Line::Json(json!({ "id": "title", "type": "prompt", "message": "/rename" }))
}

#[test]
fn a_title_is_written_beside_the_turn_and_is_no_part_of_it() {
    let (mut bench, id) = Bench::prompted(setup());
    assert_eq!(bench.order(Command::Title), []);
    assert_eq!(bench.fake.told(), [asked()]);
    // OMP answers at once, and has the title some time after.
    assert_eq!(bench.says(done("title")), []);
    let title = Event::Titled("Fix login".into());
    assert_eq!(bench.says(renamed("Fix login")), [title]);
    assert_eq!(bench.says(output("Session renamed to Fix login.")), []);
    let finished = [Event::TurnEnded(TurnOutcome::Finished)];
    assert_eq!(bench.says(result(&id, "completed")), finished);
}

#[test]
fn that_there_is_no_title_is_not_said_in_the_thread() {
    for why in [NONE, "Rename failed: Overloaded", "In other words"] {
        let (mut bench, _) = Bench::prompted(setup());
        bench.order(Command::Title);
        bench.says(done("title"));
        assert_eq!(bench.says(output(why)), [], "{why}");
    }
}

#[test]
fn what_a_command_of_the_users_says_meanwhile_is_theirs() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.order(Command::Title);
    bench.says(done("title"));
    bench.says(result(&id, "completed"));
    bench.order(Command::Prompt {
        text: "/jobs".into(),
        files: Vec::new(),
        setup: setup(),
    });
    let id = Fake::prompt(&bench.fake.told()).unwrap();
    let printed = Event::Printed("No jobs".into());
    assert_eq!(bench.says(output("No jobs")), [printed]);
    assert_eq!(bench.says(output(NONE)), []);
    let finished = [Event::TurnEnded(TurnOutcome::Finished)];
    assert_eq!(bench.says(done(&id)), finished);
}

#[test]
fn a_title_comes_after_a_stop_too_and_a_process_tells_of_the_one_there_is() {
    let (mut bench, _) = Bench::prompted(setup());
    bench.order(Command::Title);
    bench.order(Command::Stop);
    let title = Event::Titled("Fix login".into());
    assert_eq!(bench.says(renamed("Fix login")), [title]);

    // One that was opened in a terminal has a mark for its tab.
    for (name, plain) in [
        ("\u{1f511} LOGIN: Fix login", "Fix login"),
        ("Fix login", "Fix login"),
        ("OMP 19: What is new", "OMP 19: What is new"),
    ] {
        let mut bench = Bench::new();
        bench.order(Command::Side(SideOrder::Remember(setup())));
        let told = bench.says(json!({
            "type": "response", "id": "state", "command": "get_state", "success": true,
            "data": { "sessionId": "s-1", "sessionName": name },
        }));
        assert!(told.contains(&Event::Titled(plain.into())), "{told:?}");
    }
}

/// What comes of asking for the title of another agent's conversation, where
/// OMP says these; and what it was given to read.
fn asks(name: &str, says: &[Value]) -> (Result<String, String>, Vec<Value>) {
    let folder = Folder::new(name, &[("a", "")]);
    let fake = Fake::default();
    let wanted = Wanted {
        name: "title-7-0".to_owned(),
        session: Some("p-1".into()),
        said: vec!["hi".into(), "The build\nis red".into()],
        at: 0,
    };
    let title = std::thread::scope(|scope| {
        let asks = scope.spawn(|| titles::ask(&fake, &folder, &wanted));
        while fake.started() == 0 {
            std::thread::yield_now();
        }
        for said in says {
            fake.says(said.clone());
        }
        asks.join().unwrap()
    });
    assert!(fake.ended(0));
    assert_eq!(fake.told(), [asked()]);
    let at = folder.join("title-7-0.jsonl");
    assert!(fake.args().contains(&format!("--resume {}", at.display())));
    let lines = std::fs::read_to_string(at).unwrap();
    let lines = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    (title.map(|title| title.to_string()), lines.collect())
}

#[test]
fn another_agents_conversation_gets_a_title_from_a_session_with_what_was_said() {
    let (title, session) = asks("title-told", &[done("title"), renamed("Mend the build")]);
    assert_eq!(title.as_deref(), Ok("Mend the build"));
    let [header, first, last] = &session[..] else {
        panic!("{session:?}");
    };
    assert_eq!(header["continuationOf"], "p-1");
    assert_eq!(first["message"]["content"][0]["text"], "hi");
    assert_eq!(last["message"]["content"][0]["text"], "The build\nis red");
    assert_eq!(last["parentId"], first["id"]);

    let (none, _) = asks("title-none", &[done("title"), output(NONE)]);
    assert_eq!(none.unwrap_err(), NONE);
}
