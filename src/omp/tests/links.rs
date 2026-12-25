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
