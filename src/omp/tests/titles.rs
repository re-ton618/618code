//! The titles OMP writes, as 19.8.14 tells of them.

use std::fs;
use std::io::Write;
use std::path::Path;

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
        // One that was asked for before may be told of only now.
        let late = output("Session renamed to Fix login.");
        assert_eq!(bench.says(late), [], "{why}");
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
/// OMP says these and has written that; what it was given to read, and what is
/// noted of the cost.
fn asks(
    name: &str,
    says: &[Value],
    writes: &str,
) -> (Result<String, String>, Vec<Value>, Vec<Value>) {
    let data = Folder::new(name, &[("a", "")]);
    let fake = Fake::default();
    let wanted = Wanted {
        name: "title-7-0".to_owned(),
        session: Some("p-1".into()),
        folder: "/home/me/app".into(),
        said: vec!["hi".into(), "The build\nis red".into()],
        at: 0,
    };
    let at = data.join("title").join("session.jsonl");
    let read = |at: &Path| -> Vec<Value> {
        let lines = fs::read_to_string(at).unwrap_or_default();
        let lines = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        lines.collect()
    };
    let (title, session) = std::thread::scope(|scope| {
        let asks = scope.spawn(|| titles::ask(&fake, &data, &wanted));
        while fake.started() == 0 {
            std::thread::yield_now();
        }
        let session = read(&at);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |at: &Path| fs::metadata(at).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&at), mode(at.parent().unwrap())), (0o600, 0o700));
        }
        let mut file = fs::OpenOptions::new().append(true).open(&at).unwrap();
        file.write_all(writes.as_bytes()).unwrap();
        for said in says {
            fake.says(said.clone());
        }
        while !fake.ended(0) {
            std::thread::yield_now();
        }
        fake.is_gone(0, "");
        (asks.join().unwrap(), session)
    });
    assert_eq!(fake.told(), [asked()]);
    assert!(fake.args().contains(&format!("--resume {}", at.display())));
    assert!(!at.parent().unwrap().exists(), "nobody needs it any more");
    let noted = read(&data.join("titles/title-7-0.jsonl"));
    (title.map(|title| title.to_string()), session, noted)
}

#[test]
fn another_agents_conversation_gets_a_title_and_only_the_cost_is_noted() {
    let used = json!({
        "type": "model_usage", "id": "e32dee5c", "purpose": "title", "usage": { "input": 513 },
        "completion": { "prompt": "The build is red" },
    });
    let told = [done("title"), renamed("Mend the build")];
    let (title, session, noted) = asks("title-told", &told, &format!("{used}\n"));
    assert_eq!(title.as_deref(), Ok("Mend the build"));
    let [_, first, last] = &session[..] else {
        panic!("{session:?}");
    };
    assert_eq!(first["message"]["content"][0]["text"], "hi");
    assert_eq!(last["message"]["content"][0]["text"], "The build\nis red");
    assert_eq!(last["parentId"], first["id"]);
    let [header, cost] = &noted[..] else {
        panic!("{noted:?}");
    };
    assert_eq!(header["continuationOf"], "p-1");
    assert_eq!(cost["usage"]["input"], 513);
    assert!(cost["completion"].is_null());

    // Nothing is left where no model was asked.
    let (none, _, noted) = asks("title-none", &[done("title"), output(NONE)], "");
    assert_eq!((none.unwrap_err().as_str(), noted.len()), (NONE, 0));
    // It costs without a title too.
    let told = [done("title"), output(NONE)];
    let (_, _, noted) = asks("title-paid", &told, &format!("{used}\n"));
    assert_eq!(noted.len(), 2);
}
