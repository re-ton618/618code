//! Commands OMP carries out itself, in the frames it says them with.

use serde_json::{Value, json};

use super::{Bench, FOLDER, answer, result, setup};
use crate::agent::{Command, Event, MadeRoom, Past, Slash, TurnOutcome};
use crate::omp::{commands, history};
use crate::testing::Fake;

/// One whose thread was sent `text`, and the id of its prompt.
fn sent(text: &'static str) -> (Bench, String) {
    let mut bench = Bench::new();
    bench.order(Command::Prompt {
        text: text.into(),
        files: Vec::new(),
        setup: setup(),
    });
    bench.fake.is_ready("acme/one");
    bench.events();
    let id = Fake::prompt(&bench.fake.told()).unwrap();
    (bench, id)
}

fn done(id: &str) -> Value {
    json!({
        "id": id, "type": "response", "command": "prompt", "success": true,
        "data": { "agentInvoked": false },
    })
}

fn output(text: &str) -> Value {
    json!({ "type": "command_output", "text": text })
}

fn state(id: &str, tokens: u32) -> Value {
    json!({
        "id": id, "type": "response", "command": "get_state", "success": true,
        "data": { "sessionId": "s-1", "contextUsage": { "tokens": tokens } },
    })
}

fn finished() -> Event {
    Event::TurnEnded(TurnOutcome::Finished)
}

#[test]
fn a_command_of_omps_own_is_answered_without_a_turn() {
    let (mut bench, id) = sent("/jobs");
    let printed = "Background Jobs\nRunning: 0\n\n```text\n[Look] task (completed)\n```";
    let events = bench.says(output(printed));
    let shown = "Background Jobs\nRunning: 0\n\n[Look] task (completed)";
    assert_eq!(events, [Event::Printed(shown.into())]);
    assert_eq!(bench.says(done(&id)), [finished()]);
}

#[test]
fn room_is_made_after_the_command_was_answered_and_told_with_how_much() {
    let (mut bench, id) = sent("/compact");
    assert!(bench.says(done(&id)).is_empty(), "it goes on");
    let began = bench.says(json!({ "type": "manual_compaction_start" }));
    assert!(matches!(began[..], [Event::Doing(_)]));
    let end = json!({
        "type": "manual_compaction_end", "aborted": false, "result": {
            "summary": "## Goal", "firstKeptEntryId": "c6d4c96d", "tokensBefore": 11653,
            "details": { "readFiles": [], "modifiedFiles": [] },
        },
    });
    assert!(bench.says(end).is_empty());
    let says = "Soft compacted. Tokens: 11650 -> 10684 (saved 966).";
    assert!(bench.says(output(says)).is_empty());
    assert_eq!(bench.told(), ["get_state"]);
    let room = MadeRoom {
        before: 11653,
        after: Some(10684),
        summary: "## Goal".into(),
    };
    let told = bench.says(state("room", 10684));
    let used = Event::ContextChanged { used: 10684 };
    assert_eq!(told, [Event::MadeRoom(room), used, finished()]);
}

#[test]
fn where_no_room_is_made_the_command_says_why() {
    let end = |rest: Value| {
        let mut end = json!({ "type": "manual_compaction_end", "aborted": false });
        end.as_object_mut()
            .unwrap()
            .extend(rest.as_object().unwrap().clone());
        end
    };
    let small = "Nothing to compact (session too small)";
    let (mut bench, id) = sent("/compact");
    bench.says(done(&id));
    bench.says(end(json!({ "skipped": true, "errorMessage": small })));
    let told = [Event::Printed(small.into()), finished()];
    assert_eq!(bench.says(output(small)), told);

    // This one is answered last.
    let (mut bench, id) = sent("/handoff");
    bench.says(json!({ "type": "manual_compaction_start", "mode": "handoff" }));
    bench.says(end(json!({ "skipped": true, "errorMessage": small })));
    assert_eq!(bench.says(output(small)), [Event::Printed(small.into())]);
    assert_eq!(bench.says(done(&id)), [finished()]);

    let (mut bench, id) = sent("/compact");
    bench.says(done(&id));
    bench.says(end(json!({ "errorMessage": "Overloaded" })));
    let why = "Soft compaction failed: Overloaded";
    let failed = TurnOutcome::Failed(why.into());
    assert_eq!(bench.says(output(why)), [Event::TurnEnded(failed)]);

    // Stopped, it says no more, and the next message goes out.
    let (mut bench, id) = sent("/compact");
    bench.says(done(&id));
    bench.order(Command::Stop);
    let cancelled = "Compaction cancelled";
    let end = end(json!({ "aborted": true, "errorMessage": cancelled }));
    assert!(bench.says(end).is_empty());
    bench.answers("stop");
    bench.told();
    bench.prompt(setup());
    assert_eq!(bench.told(), ["prompt"]);
}

#[test]
fn a_turn_that_makes_room_at_its_end_waits_to_be_told_how_much() {
    let (mut bench, id) = Bench::prompted(setup());
    let end = json!({
        "type": "auto_compaction_end", "action": "handoff", "aborted": false, "willRetry": false,
        "result": { "summary": "## Goal", "tokensBefore": 24547 },
    });
    bench.says(end);
    assert!(bench.says(result(&id, "completed")).is_empty());
    let told = bench.says(state("room", 10921));
    assert!(matches!(told[0], Event::MadeRoom(_)), "{told:?}");
    assert_eq!(told.last(), Some(&finished()));
}

#[test]
fn a_command_that_became_a_message_says_which_a_past_has() {
    let (mut bench, id) = sent("/colour red");
    bench.says(json!({ "id": id, "type": "response", "command": "prompt", "success": true }));
    bench.says(json!({ "type": "agent_start" }));
    let message = json!({
        "type": "message_end", "messageId": "msg-3", "message": {
            "role": "user", "attribution": "user", "timestamp": 1798057566188i64,
            "content": [{ "type": "text", "text": "Say the colour red in one word." }],
        },
    });
    let at = 1798057566188;
    assert_eq!(bench.says(message.clone()), [Event::Reworded { at }]);
    assert!(bench.says(message).is_empty(), "once");

    // One OMP does not know goes to the model as it is.
    let (mut bench, _) = sent("/nosuch hi");
    let message = json!({
        "type": "message_end", "message": {
            "role": "user", "attribution": "user", "timestamp": 1798057569613i64,
            "content": [{ "type": "text", "text": "/nosuch hi" }],
        },
    });
    assert!(bench.says(message).is_empty());
}

#[test]
fn a_command_of_an_extension_answers_with_a_notice() {
    let (mut bench, id) = sent("/autoresearch off");
    let notice = json!({
        "type": "extension_ui_request", "id": "16007338", "method": "notify",
        "message": "Autoresearch mode disabled", "notifyType": "info",
    });
    let told = [Event::Printed("Autoresearch mode disabled".into())];
    assert_eq!(bench.says(notice), told);
    let mut ended = result(&id, "completed");
    ended["agentInvoked"] = false.into();
    assert_eq!(bench.says(ended), [finished()]);
}

#[test]
fn a_plan_is_gone_on_with_or_changed_in_words() {
    let asks = json!({
        "type": "extension_ui_request", "id": "p1", "method": "select", "approval": true,
        "title": "Approve plan \"hi\" and start implementation?\n\n# Create hello.txt",
        "options": ["Approve and execute", "Refine plan"], "planFilePath": "/tmp/hi-plan.md",
    });
    let replies = |text: &'static str| {
        let (mut bench, _) = sent("/plan Make hello.txt");
        let asked = super::asked(&bench.says(asks.clone()));
        bench.order(Command::Reply {
            request: asked,
            text: text.into(),
        });
        bench.fake.told()
    };
    let line = |value: Value| super::Line::Json(value);
    let is = |value| line(json!({ "type": "extension_ui_response", "id": "p1", "value": value }));
    assert_eq!(replies("Approve and execute"), [is("Approve and execute")]);
    let steer = line(json!({ "type": "steer", "message": "In a folder" }));
    assert_eq!(replies("In a folder"), [is("Refine plan"), steer]);
}

#[test]
fn what_was_said_before_a_summary_is_told_too() {
    let message = |at: i64, text: &str| json!({ "role": "user", "attribution": "user", "timestamp": at, "content": text });
    let mut bench = Bench::new();
    bench.order(Command::Remember(setup()));
    bench.told();
    bench.fake.is_ready("acme/one");
    bench.events();
    assert_eq!(bench.told(), ["get_entries"]);

    let entry = |id: &str, parent: Option<&str>, message: Value| json!({ "type": "message", "id": id, "parentId": parent, "message": message });
    let mut events = bench.says(json!({
        "type": "response", "id": "past", "command": "get_entries", "success": true,
        "data": { "leafId": "f", "entries": [
            entry("a", None, message(10, "Go")),
            entry("b", Some("a"), message(15, "A way that was left")),
            entry("d", Some("a"), answer(20, "Done.")),
            { "type": "compaction", "id": "e", "parentId": "d", "summary": "## Goal",
              "timestamp": "1970-01-01T00:00:00.040Z", "tokensBefore": 11971,
              "tokensAfter": 11015, "method": "handoff" },
            entry("f", Some("e"), message(50, "And")),
        ] },
    }));
    let Some(Event::Remembered(Ok(past))) = events.pop() else {
        panic!("the past");
    };
    let prompts = past.iter().filter_map(|past| match past {
        Past::Prompt { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(prompts.collect::<Vec<_>>(), ["Go", "And"]);
    let room = Past::Event {
        at: 40,
        event: Event::MadeRoom(MadeRoom {
            before: 11971,
            after: Some(11015),
            summary: "## Goal".into(),
        }),
    };
    // It is of the turn before it, which did not go on until then.
    let end = Past::Event {
        at: 20,
        event: finished(),
    };
    let at = past.iter().position(|past| *past == room).unwrap();
    assert_eq!(past[at + 1], end);
}

#[test]
fn a_skill_the_user_asked_for_is_a_message_of_theirs() {
    let skill = json!({
        "role": "custom", "customType": "skill-prompt", "attribution": "user", "timestamp": 30,
        "content": "[IMPORTANT: User invoked the \"greet\" skill]", "display": true,
        "details": { "name": "greet", "prompt": "/skill:greet Ann", "args": "Ann" },
    });
    let first = json!({ "role": "user", "timestamp": 10, "content": "Go" });
    let messages = [first, answer(20, "Gone."), skill, answer(40, "Hello, Ann!")];
    let past = history::past(&messages, FOLDER, 0, || 1).past;
    let prompt = Past::Prompt {
        at: 30,
        text: "/skill:greet Ann".into(),
    };
    assert!(past.contains(&prompt), "{past:?}");
    let ends = past
        .iter()
        .filter(|past| matches!(past, Past::Event { event, .. } if *event == finished()));
    assert_eq!(ends.count(), 2);
}

#[test]
fn what_does_not_belong_here_is_left_out_of_the_commands() {
    let told = json!([
        { "name": "model", "aliases": ["models"], "source": "builtin", "description": "Show" },
        { "name": "move", "aliases": ["cd"], "source": "builtin", "description": "Move" },
        { "name": "compact", "source": "builtin", "description": "Compact the\n conversation",
          "input": { "hint": "[focus]" } },
        { "name": "deploy", "source": "file", "description": "Ships it" },
        { "name": "skill:greet", "source": "skill", "description": "Greets",
          "input": { "hint": "arguments" } },
    ]);
    let slashes = commands::read(&told);
    let slash = |name: &'static str, about: &'static str, takes: &'static str| Slash {
        name: name.into(),
        about: about.into(),
        takes: takes.into(),
        skill: name.starts_with("skill:"),
    };
    let offered = [
        slash("compact", "Compact the conversation", "[focus]"),
        slash("deploy", "Ships it", ""),
        slash("skill:greet", "Greets", "what to do"),
    ];
    assert_eq!(slashes.offered, offered);
}

/// What a turn that made room ends with, where nobody could say how much.
fn made_room() -> [Event; 2] {
    let room = MadeRoom {
        before: 11653,
        after: None,
        summary: "## Goal".into(),
    };
    [Event::MadeRoom(room), finished()]
}

fn summed_up(kind: &str) -> Value {
    json!({
        "type": kind, "aborted": false,
        "result": { "summary": "## Goal", "tokensBefore": 11653 },
    })
}

/// It was woken as the room was made, and works on.
fn works_on(bench: &mut Bench) {
    assert_eq!(
        bench.says(super::text("Built."))[..],
        [Event::TextChunk("Built.".into())]
    );
    // Late: how much room there is.
    assert!(bench.says(state("room", 10684)).is_empty());
    let asks = json!({
        "type": "extension_ui_request", "id": "r1", "method": "confirm", "title": "Go on?",
    });
    super::asked(&bench.says(asks));
    let end = json!({ "type": "agent_end", "messages": [{ "stopReason": "stop" }] });
    assert_eq!(bench.says(end), [finished()]);
}

#[test]
fn an_agent_that_wakes_as_room_is_made_begins_a_turn_of_its_own() {
    let wakes = json!({ "type": "agent_start" });
    let woken = |bench: &mut Bench| {
        let [room, end] = made_room();
        assert_eq!(bench.says(wakes.clone()), [room, end, Event::Woke]);
        works_on(bench);
    };
    // In the order OMP was heard to say it.
    let (mut bench, id) = sent("/compact");
    bench.says(done(&id));
    bench.says(json!({ "type": "manual_compaction_start" }));
    bench.says(summed_up("manual_compaction_end"));
    bench.says(output(
        "Soft compacted. Tokens: 11650 -> 10684 (saved 966).",
    ));
    woken(&mut bench);

    // This one is answered last, which then is of no turn.
    let (mut bench, id) = sent("/handoff");
    bench.says(summed_up("manual_compaction_end"));
    bench.says(output("Handed off."));
    let [room, end] = made_room();
    assert_eq!(bench.says(wakes.clone()), [room, end, Event::Woke]);
    assert!(bench.says(done(&id)).is_empty());
    works_on(&mut bench);

    // It made the room by itself.
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(summed_up("auto_compaction_end"));
    bench.says(result(&id, "completed"));
    woken(&mut bench);

    // One that is still at its turn goes on with it.
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(summed_up("auto_compaction_end"));
    assert!(bench.says(wakes).is_empty());
    assert_eq!(bench.says(state("room", 9)).len(), 2);
    assert_eq!(bench.says(result(&id, "completed")), [finished()]);
}

#[test]
fn a_command_ends_at_a_colon_too() {
    let (mut bench, id) = sent("/compact:the harbor");
    assert!(bench.says(done(&id)).is_empty(), "it goes on");
}

#[test]
fn a_message_that_begins_like_a_command_is_none_to_omp() {
    let sent = |text: &'static str| {
        let mut bench = Bench::new();
        bench.order(Command::Prompt {
            text: text.into(),
            files: Vec::new(),
            setup: setup(),
        });
        bench.fake.is_ready("acme/one");
        bench.events();
        let told = bench.fake.told();
        let text = told.iter().find_map(|line| match line {
            super::Line::Prompt { text, .. } => Some(text.clone()),
            super::Line::Json(_) => None,
        });
        text.unwrap()
    };
    // OMP has an /effort too, which the app does not let through.
    assert_eq!(
        sent("/effort high is too slow"),
        " /effort high is too slow"
    );
    assert_eq!(sent("/compact the end"), "/compact the end");
    let kept = json!({ "role": "user", "timestamp": 10, "content": " /effort high is too slow" });
    let past = history::past([&kept], FOLDER, 0, || 1).past;
    let prompt = Past::Prompt {
        at: 10,
        text: "/effort high is too slow".into(),
    };
    assert_eq!(past[0], prompt);
}
