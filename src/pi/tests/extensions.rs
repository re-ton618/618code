//! What Pi 1.10 says as its extensions do more than to ask.

use super::*;
use crate::speed::Speed;

/// The answer to what is asked once the command `id` is handled.
fn looked(id: &str, data: Value) -> Value {
    json!({
        "type": "response", "id": format!("{id}-handled"), "command": "get_state",
        "success": true, "data": data,
    })
}

#[test]
fn a_run_that_a_command_had_begin_is_waited_for() {
    let (mut bench, id) = Bench::sent("/askme");
    bench.answers(&id, "handled");
    let state = json!({ "sessionId": "s-1", "isStreaming": true });
    assert_eq!(bench.says(looked(&id, state)), []);
    bench.says(json!({ "type": "agent_start" }));
    assert_eq!(bench.settles(), ended(TurnOutcome::Finished));
}

#[test]
fn a_command_may_go_to_another_session() {
    let (mut bench, id) = Bench::sent("/askme");
    bench.answers(&id, "handled");
    let state = json!({ "sessionId": "s-2", "isStreaming": false });
    let named = Event::SessionNamed("s-2".into());
    let over = Event::TurnEnded(TurnOutcome::Finished);
    assert_eq!(bench.says(looked(&id, state)), [named, over]);
}

#[test]
fn a_command_that_fails_says_why() {
    let (mut bench, id) = Bench::sent("/askme");
    let broke = json!({
        "type": "extension_error", "extensionPath": "command:askme", "event": "command",
        "error": "it broke",
    });
    assert_eq!(bench.says(broke), []);
    bench.answers(&id, "handled");
    assert_eq!(bench.says(looked(&id, json!({}))), failed("it broke"));
}

#[test]
fn what_a_stopped_command_still_asks_is_not_of_the_next_turn() {
    let (mut bench, id) = Bench::sent("/askme");
    bench.order(Command::Stop);
    bench.prompt("Next", setup());
    bench.says(json!({ "type": "response", "id": "stop", "command": "abort", "success": true }));
    bench.told();
    let ask = json!({
        "type": "extension_ui_request", "id": "a", "method": "confirm", "title": "Late?",
        "message": "m",
    });
    assert_eq!(bench.says(ask.clone()), []);
    let cancelled = json!({ "type": "extension_ui_response", "id": "a", "cancelled": true });
    assert_eq!(bench.fake.told(), [Line::Json(cancelled)]);
    let says = json!({
        "type": "extension_ui_request", "id": "b", "method": "notify", "message": "got false",
    });
    assert_eq!(bench.says(says), []);
    // It is over: what is asked now is of the next.
    assert_eq!(bench.answers(&id, "handled"), []);
    asked(bench.says(ask));
}

#[test]
fn what_a_script_calls_is_no_row() {
    let mut bench = Bench::working();
    let mut begins = |id: &str, parent: Value| {
        bench.says(json!({
            "type": "tool_execution_start", "toolCallId": id, "toolName": "bash",
            "args": { "command": "echo one" }, "parentToolCallId": parent,
        }))
    };
    assert_eq!(begins("c", Value::Null).len(), 1);
    assert_eq!(begins("c/1", "c".into()), []);
}

#[test]
fn what_is_not_spent_on_an_answer_counts_too() {
    let usage = json!({
        "input": 1000, "output": 1000, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2000,
        "cost": { "total": 1 },
    });
    let spent = || {
        Event::Spent(Spent {
            given: 1000,
            cached: 0,
            written: 1000,
            cost: 1.0,
            speed: Speed::default(),
        })
    };
    let mut bench = Bench::working();
    let result = json!({ "type": "message_end", "message": {
        "role": "toolResult", "toolCallId": "c", "content": [], "usage": usage,
    } });
    assert_eq!(bench.says(result), [spent()]);
    bench.settles();
    // It keeps the model's cache warm between two turns.
    let warmed = json!({ "type": "entry_appended", "entry": {
        "type": "usage", "kind": "cache_warm", "provider": "acme", "model": "one", "usage": usage,
    } });
    assert_eq!(bench.says(warmed), []);
    let woke = bench.says(json!({ "type": "agent_start" }));
    assert_eq!(woke, [Event::Woke, spent()]);
}
