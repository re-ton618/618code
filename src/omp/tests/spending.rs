//! What becomes of a thread that comes to its limit, and what the process is
//! told that goes on with one. The frames are as OMP sent them.

use serde_json::{Value, json};

use super::*;
use crate::agent::SideOrder;
use crate::omp::guard::Way;
use crate::omp::links::{Found, found, tells};
use crate::omp::process::Frame;

const CAP: &str = "Cost cap reached: this session spent $0.0048 of its $0.0002 cap \
                   (--max-cost / session.maxCost), so the next model request was not sent.";

fn limited(session: Option<&'static str>) -> TurnSetup {
    TurnSetup {
        session: session.map(Into::into),
        limits: Limits {
            warn: Some(1.0),
            stop: Some(5.0),
        },
        ..setup()
    }
}

fn notice(level: &str, says: &str) -> Value {
    json!({ "type": "notice", "level": level, "message": says, "source": "cost-gate" })
}

fn capped(id: &str) -> Value {
    json!({
        "type": "prompt_result", "id": id, "agentInvoked": true, "status": "error",
        "sessionSettled": true,
        "error": { "message": CAP, "retryable": false, "code": "cost_cap" },
    })
}

const STOPPED: Event = Event::TurnEnded(TurnOutcome::Stopped);

fn reached(spent: f64) -> Event {
    Event::LimitReached { spent: Some(spent) }
}

#[test]
fn the_limit_stops_a_turn_and_takes_no_message() {
    let (mut bench, id) = Bench::prompted(limited(None));
    assert!(
        bench
            .fake
            .args()
            .contains("--warn-cost 1.000000 --max-cost 5.000000")
    );
    bench.says(json!({ "type": "agent_start" }));
    let warning = "Cost warning: this session has spent $0.0048, past its $0.0001 warning \
                   threshold (--warn-cost / session.warnCost).";
    assert_eq!(bench.says(notice("warning", warning)), [Event::LimitNear]);
    assert!(bench.says(notice("error", CAP)).is_empty());
    assert_eq!(bench.says(capped(&id)), [reached(0.0048), STOPPED]);

    // The next one is not even begun with.
    bench.prompt(limited(None));
    let id = Fake::prompt(&bench.fake.told()).expect("it is prompted");
    bench.says(notice("error", CAP));
    let told = [Event::NotTaken, reached(0.0048)];
    assert_eq!(bench.says(capped(&id)), told);
}

#[test]
fn a_limit_of_omps_own_settings_is_told_as_omp_does() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(json!({ "type": "agent_start" }));
    assert!(bench.says(notice("warning", "Cost warning")).is_empty());
    let failed = Event::TurnEnded(TurnOutcome::Failed(CAP.into()));
    assert_eq!(bench.says(capped(&id)), [failed]);
}

#[test]
fn a_question_on_the_side_that_is_refused_tells_of_the_limit_too() {
    let mut bench = Bench::new();
    bench.order(Command::Side(SideOrder::Ask {
        question: "Say hi.".into(),
        files: Vec::new(),
        setup: limited(None),
    }));
    bench.fake.is_ready("acme/one");
    bench.events();
    bench.says(json!({
        "id": "btw-kept", "type": "response", "command": "get_btw_history", "success": true,
        "data": { "records": [] },
    }));
    let record = |status: &str| {
        let mut record = json!({
            "question": "Say hi.", "answer": "", "status": status, "id": "1602042a9c7b61ef",
            "createdAt": 1_798_162_831_985_i64, "updatedAt": 1_798_162_832_035_i64,
        });
        if status == "error" {
            record["error"] = CAP.into();
        }
        json!({ "type": "btw_record", "record": record })
    };
    assert!(bench.says(record("running")).is_empty());
    let [told, ended] = <[Event; 2]>::try_from(bench.says(record("error"))).unwrap();
    assert_eq!(told, Event::Side(Box::new(reached(0.0048))));
    let plain = |event: &Event| match event {
        Event::TurnEnded(TurnOutcome::Failed(why)) => !why.contains("--max-cost"),
        _ => false,
    };
    assert!(matches!(ended, Event::Side(event) if plain(&event)));
}

/// OMP goes on from what the session's own file has.
#[test]
fn a_process_that_goes_on_is_given_what_the_subagents_left_of_the_limit() {
    let mut bench = Bench::new();
    bench.prompt(limited(Some("kept")));
    assert_eq!(bench.fake.started(), 0, "it is added up first");
    let heard = bench.hears.blocking_recv().expect("nothing was taken");
    let spent = |said: &Value| found(said).map(|found| found.spent);
    assert!(matches!(&heard.frame, Frame::Said(said) if spent(said) == Some(0.0)));
    let way = Ok(Way::plain(FOLDER));
    let told = Heard {
        frame: Frame::Said(tells(&Found { spent: 1.5, way })),
        ..heard
    };
    bench.omp.take(bench.now, told, &mut Vec::new());
    let args = bench.fake.args();
    assert!(args.contains("--session-id kept --warn-cost 0.000001 --max-cost 3.500000"));
    bench.fake.is_ready("acme/one");
    bench.events();
    let id = Fake::prompt(&bench.fake.told()).expect("it is prompted");
    // What it says it spent is without them.
    bench.says(json!({ "type": "agent_start" }));
    assert_eq!(bench.says(capped(&id))[0], reached(1.5048));
}

/// As it is when a subagent was the one to spend the last of it: OMP wakes the
/// thread's agent, and has no prompt to end.
#[test]
fn the_limit_stops_a_turn_the_agent_began_by_itself() {
    for role in ["custom", "toolResult", "user"] {
        let (mut bench, id) = Bench::prompted(limited(None));
        bench.says(json!({ "type": "agent_start" }));
        bench.says(result(&id, "completed"));
        assert_eq!(bench.says(json!({ "type": "agent_start" })), [Event::Woke]);
        assert!(bench.says(notice("error", CAP)).is_empty());
        let end = |role: &str| {
            json!({
                "type": "agent_end", "yielded": true, "isTerminal": true,
                "messages": [{ "role": role, "content": "Background job done." }],
            })
        };
        assert_eq!(bench.says(end(role)), [reached(0.0048), STOPPED], "{role}");
        // The next one has nothing of it.
        bench.says(json!({ "type": "agent_start" }));
        let finished = Event::TurnEnded(TurnOutcome::Finished);
        assert_eq!(bench.says(end("custom")), [finished], "{role}");
    }
}

/// Something beside the conversation was refused as the answer was whole.
#[test]
fn an_answer_that_is_whole_is_no_stop() {
    let (mut bench, id) = Bench::prompted(limited(None));
    bench.says(json!({ "type": "agent_start" }));
    bench.says(result(&id, "completed"));
    bench.says(json!({ "type": "agent_start" }));
    bench.says(notice("error", CAP));
    let events = bench.says(json!({
        "type": "agent_end", "yielded": true,
        "messages": [{ "role": "assistant", "stopReason": "stop", "content": "Done." }],
    }));
    assert_eq!(events, [Event::TurnEnded(TurnOutcome::Finished)]);
}
