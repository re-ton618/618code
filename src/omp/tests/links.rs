//! What a process that gave way to another still says. The real one answers what
//! it was told before its input closed, and tells that it was cut.

use serde_json::json;

use super::*;
use crate::agent::SideOrder;

fn full() -> TurnSetup {
    TurnSetup {
        permission: Permission::Full,
        ..setup()
    }
}

/// The one that gave way tells of its state, then goes, and the next is ready.
fn gives_way(bench: &mut Bench) -> Vec<Event> {
    assert!(bench.fake.ended(0));
    bench.fake.is_ready("acme/one");
    let mut events = bench.events();
    bench.fake.is_gone(0, "");
    events.extend(bench.events());
    assert_eq!(bench.fake.started(), 2);
    bench.told();
    bench.fake.is_ready("acme/one");
    events.extend(bench.events());
    events
}

#[test]
fn what_is_to_ask_begins_with_no_yes_of_a_projects() {
    for (permission, mode) in [
        (Permission::Ask, "always-ask"),
        (Permission::Edit, "write"),
        (Permission::Full, "yolo"),
    ] {
        let mut bench = Bench::new();
        bench.prompt(TurnSetup {
            permission,
            ..setup()
        });
        let args = bench.fake.args();
        assert!(args.contains(&format!("--approval-mode {mode}")), "{args}");
        let file = args.split_once("--config ").map(|(_, file)| file);
        assert_eq!(file.is_some(), permission != Permission::Full);
        if let Some(file) = file {
            let says = std::fs::read_to_string(file.split(' ').next().unwrap()).unwrap();
            let says: Value = serde_json::from_str(&says).unwrap();
            // Nothing is not enough: what the project has would show through.
            assert_eq!(says["tools"], json!({ "approval": null }));
            assert!(says["bash"].as_object().unwrap().contains_key("patterns"));
        }
    }
}

#[test]
fn a_message_waits_for_the_next_process_whatever_the_one_before_still_says() {
    let mut bench = Bench::new();
    bench.order(Command::TellContext(setup()));
    bench.prompt(full());
    gives_way(&mut bench);
    let id = Fake::prompt(&bench.fake.told()).expect("it is prompted");
    let finished = [Event::TurnEnded(TurnOutcome::Finished)];
    assert_eq!(bench.says(result(&id, "completed")), finished);

    // As does one that was sent after a stop.
    let mut bench = Bench::new();
    bench.prompt(setup());
    bench.order(Command::Stop);
    bench.prompt(full());
    gives_way(&mut bench);
    assert_eq!(bench.told(), ["prompt"]);
}

#[test]
fn the_past_is_asked_of_the_next_process_where_the_one_before_did_not_tell_it() {
    for asked in [false, true] {
        let mut bench = Bench::new();
        bench.order(Command::Remember(setup()));
        if asked {
            bench.fake.is_ready("acme/one");
            bench.events();
        }
        bench.order(Command::Side(SideOrder::Remember(full())));
        gives_way(&mut bench);
        let told = bench.told();
        assert!(told.contains(&"get_entries".to_owned()), "{told:?}");
        assert!(told.contains(&"get_btw_history".to_owned()), "{told:?}");
    }
}

#[test]
fn an_answer_on_the_side_that_a_new_permission_cut_says_why() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(result(&id, "completed"));
    bench.order(Command::Side(SideOrder::Ask {
        question: "Why?".into(),
        files: Vec::new(),
        setup: setup(),
    }));
    bench.says(json!({
        "id": "btw-kept", "type": "response", "command": "get_btw_history", "success": true,
        "data": { "records": [] },
    }));
    let record = |status: &str| {
        json!({ "type": "btw_record", "record": {
            "question": "Why?", "answer": "", "status": status, "id": "1602042a9c7b61ef",
            "createdAt": 1_798_162_831_985_i64, "updatedAt": 1_798_162_832_035_i64,
        } })
    };
    bench.says(record("running"));
    bench.prompt(full());
    // OMP cancels it as its input closes.
    assert!(bench.says(record("cancelled")).is_empty());
    let why = "What the thread may do or cost changed, which ended it.";
    let cut = Event::Side(Box::new(Event::TurnEnded(TurnOutcome::Failed(why.into()))));
    assert!(gives_way(&mut bench).contains(&cut));
}

/// The thread may do less from here on.
fn lowered(bench: &mut Bench) -> Vec<Event> {
    bench.order(Command::Permit(TurnSetup {
        session: Some("s-1".into()),
        ..setup()
    }))
}

fn runs_with(permission: Permission) -> Event {
    Event::RunsWith(Some((permission, Limits::default())))
}

#[test]
fn a_process_at_rest_goes_as_the_thread_may_do_less_and_one_at_work_as_it_is_done() {
    let (mut bench, id) = Bench::prompted(full());
    assert_eq!(lowered(&mut bench), [runs_with(Permission::Full)]);
    assert!(!bench.fake.ended(0));
    let ended = bench.says(result(&id, "completed"));
    let finished = Event::TurnEnded(TurnOutcome::Finished);
    assert_eq!(ended, [finished, Event::RunsWith(None)]);
    assert!(bench.fake.ended(0));
    // The next one is begun as it is wanted, with what is chosen then.
    bench.prompt(setup());
    assert!(bench.fake.args().contains("--approval-mode always-ask"));

    let (mut bench, id) = Bench::prompted(full());
    bench.says(result(&id, "completed"));
    let told = lowered(&mut bench);
    assert_eq!(told.last(), Some(&Event::RunsWith(None)));
    assert!(bench.fake.ended(0));
    // Of one that is gone already it is told as well.
    assert_eq!(lowered(&mut bench), [Event::RunsWith(None)]);
}

#[test]
fn what_an_agent_left_running_goes_on_until_it_is_told_of() {
    let (mut bench, id) = Bench::prompted(full());
    let mut left = result(&id, "completed");
    left["sessionSettled"] = false.into();
    bench.says(left);
    assert_eq!(lowered(&mut bench), [runs_with(Permission::Full)]);
    assert!(!bench.fake.ended(0));
    let settled = bench.says(json!({ "type": "session_settled" }));
    assert_eq!(settled, [Event::RunsWith(None)]);
}

fn subagent(name: &str, status: &str) -> Value {
    json!({ "type": "subagent_lifecycle", "payload": { "id": name, "status": status } })
}

/// A thread with full access, whose agent rests while two that it handed work
/// to are at it, and that may do less by now.
fn lowered_with_two() -> Bench {
    let (mut bench, id) = Bench::prompted(full());
    for name in ["Short", "Long"] {
        bench.says(subagent(name, "started"));
    }
    let mut left = result(&id, "completed");
    left["sessionSettled"] = false.into();
    bench.says(left);
    lowered(&mut bench);
    bench.told();
    bench
}

fn tidied(bench: &mut Bench, now: i64) -> Vec<Event> {
    let mut reports = Vec::new();
    bench.now = now;
    bench.omp.tidy(now, &mut reports);
    events(reports)
}

#[test]
fn an_agent_that_wakes_goes_on_with_the_new_permission_once_the_others_are_done() {
    let mut bench = lowered_with_two();
    bench.says(subagent("Short", "completed"));
    bench.told();
    // It does nothing with what it had before, and nobody is told that it woke.
    assert!(bench.says(json!({ "type": "agent_start" })).is_empty());
    assert_eq!(bench.told(), ["abort"]);
    let call = started("call_1", "bash", json!({ "command": "rm -r a" }));
    assert!(bench.says(call).is_empty());
    bench.says(json!({ "type": "agent_end", "messages": [], "yielded": true }));
    assert!(bench.says(json!({ "type": "session_settled" })).is_empty());
    assert!(!bench.fake.ended(0), "the other one works on");

    bench.says(subagent("Long", "completed"));
    // What came of that is written down a second later.
    assert!(tidied(&mut bench, 2_000).is_empty());
    assert!(!bench.fake.ended(0));
    assert_eq!(tidied(&mut bench, 4_000), [runs_with(Permission::Ask)]);
    let told = gives_way(&mut bench);
    assert!(!told.contains(&Event::Woke));
    let args = bench.fake.args();
    assert!(args.contains("--approval-mode always-ask"), "{args}");
    assert!(args.ends_with("--session-id s-1"), "{args}");
    assert_eq!(bench.told(), ["resume"]);
    let woke = bench.says(json!({ "type": "agent_start" }));
    assert_eq!(woke, [Event::Woke]);
}

#[test]
fn a_message_that_comes_first_is_what_the_next_process_begins_with() {
    let mut bench = lowered_with_two();
    bench.says(json!({ "type": "agent_start" }));
    bench.prompt(setup());
    gives_way(&mut bench);
    assert_eq!(bench.told(), ["prompt"]);
}

#[test]
fn a_permission_that_is_given_back_leaves_the_process_as_it_was() {
    let mut bench = lowered_with_two();
    bench.says(json!({ "type": "agent_start" }));
    assert_eq!(bench.told(), ["abort"]);
    assert!(bench.order(Command::Permit(full())).is_empty());
    assert_eq!(bench.told(), ["resume"]);
    for name in ["Short", "Long"] {
        bench.says(subagent(name, "completed"));
    }
    assert!(tidied(&mut bench, 9_000).is_empty());
    assert!(!bench.fake.ended(0));
}
