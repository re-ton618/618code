//! Agents that hand work to others. What OMP says here was recorded from a
//! run with two of them, and cut to what matters.

use serde_json::{Value, json};

use super::*;
use crate::agent::{CallId, News, Spent, SubagentOrder, Task};

const READER: &str = "Reader";

fn lifecycle(status: &str) -> Value {
    json!({ "type": "subagent_lifecycle", "payload": {
        "id": READER, "agent": "task", "parentToolCallId": "call_92dd", "detached": true,
        "agentSource": "bundled", "status": status, "index": 1,
        "sessionFile": "/home/me/.omp/agent/sessions/app/01a2/Reader.jsonl",
    } })
}

fn progress(about: Option<&str>) -> Value {
    let assignment = "# Target\nRead a.txt, then run `sleep 8; date`.";
    let task = format!("Complete assignment thoroughly:\n\n{assignment}");
    json!({ "type": "subagent_progress", "payload": {
        "index": 1, "agent": "task", "task": task, "assignment": assignment,
        "progress": {
            "index": 1, "id": READER, "agent": "task", "status": "running", "task": task,
            "assignment": assignment, "description": about, "toolCount": 0, "tokens": 0,
        },
    } })
}

fn of_it(event: Value) -> Value {
    json!({ "type": "subagent_event", "payload": { "id": READER, "event": event } })
}

/// The message it writes, as it comes with every word: whole, and here
/// ahead of the word that is told as new.
fn writes(content: Value) -> Value {
    writes_at(40, content)
}

fn writes_at(at: i64, content: Value) -> Value {
    let message = json!({ "role": "assistant", "content": content, "timestamp": at });
    of_it(json!({
        "type": "message_update", "message": message,
        "assistantMessageEvent": { "type": "text_delta", "contentIndex": 0, "delta": "The" },
    }))
}

/// The answer that has its transcript, of these messages.
fn transcript(messages: Value) -> Value {
    let entry = |message: &Value| json!({ "type": "message", "message": message });
    let messages = messages.as_array().unwrap().iter().map(entry);
    let head = json!({ "type": "session", "timestamp": "2026-12-23T17:06:38.665Z" });
    let entries: Vec<Value> = [head].into_iter().chain(messages).collect();
    json!({
        "id": "subagent-past Reader", "type": "response", "command": "get_subagent_messages",
        "success": true,
        "data": { "fromByte": 0, "nextByte": 70171, "reset": false, "entries": entries },
    })
}

/// What it did so far: it read a file, and runs something.
fn past() -> Value {
    let call = |id: &str, name: &str, arguments: Value| json!({ "type": "toolCall", "id": id, "name": name, "arguments": arguments });
    transcript(json!([
        { "role": "user", "attribution": "agent", "timestamp": 10,
          "content": [{ "type": "text", "text": "Complete assignment thoroughly:" }] },
        { "role": "assistant", "timestamp": 20, "stopReason": "toolUse", "content": [
            call("call_93cf", "read", json!({ "path": "a.txt" })),
            call("call_b165", "bash", json!({ "command": "sleep 8; date" })),
        ] },
        { "role": "toolResult", "toolCallId": "call_93cf", "toolName": "read", "isError": false,
          "timestamp": 21, "content": [{ "type": "text", "text": "alpha" }] },
    ]))
}

/// A thread whose agent handed work to one, which is at it.
fn handed() -> Bench {
    let (mut bench, _) = Bench::prompted(setup());
    bench.says(lifecycle("started"));
    bench
}

fn order(bench: &mut Bench, order: SubagentOrder) -> Vec<News> {
    let name = READER.into();
    news(bench.order(Command::Subagent { name, order }))
}

/// What is told of it, and of nothing else.
fn news(events: Vec<Event>) -> Vec<News> {
    let events = events.into_iter().map(|event| match event {
        Event::Subagent { name, news } if name.as_str() == READER => news,
        other => panic!("news of the one there is, not {other:?}"),
    });
    events.collect()
}

fn did(event: Event) -> News {
    News::Did(Box::new(event))
}

/// The past that is told, as what it is of in a word each.
fn remembered(news: &[News]) -> Vec<Event> {
    let [News::Did(event)] = news else {
        panic!("its past, not {news:?}");
    };
    let Event::Remembered(Ok(past)) = &**event else {
        panic!("its past, not {event:?}");
    };
    let events = past.iter().map(|past| match past {
        Past::Event { event, .. } => event.clone(),
        other => panic!("an event, not {other:?}"),
    });
    events.collect()
}

#[test]
fn it_is_told_of_with_its_task_and_its_end_and_no_more_is_asked_for() {
    let (mut bench, _) = Bench::prompted(setup());
    assert_eq!(news(bench.says(lifecycle("started"))), [News::Began]);
    let whole = "# Target\nRead a.txt, then run `sleep 8; date`.";
    let task = |about: &'static str| Task {
        about: about.into(),
        whole: whole.into(),
    };
    assert_eq!(
        news(bench.says(progress(None))),
        [News::Tasked(task(""))],
        "without OMP's own words"
    );
    let about = "Read a file and tell the time";
    let told = news(bench.says(progress(Some(about))));
    assert_eq!(told, [News::Tasked(task(about))]);
    assert!(bench.says(progress(Some(about))).is_empty());
    // It is not followed, but the files it changes are seen.
    let mut used = progress(Some(about));
    used["payload"]["progress"]["recentTools"] = json!([{ "tool": "edit", "endMs": 7 }]);
    assert_eq!(news(bench.says(used.clone())), [News::Used]);
    assert!(bench.says(used).is_empty());
    assert!(bench.told().is_empty());

    let ended = news(bench.says(lifecycle("completed")));
    assert_eq!(ended, [did(Event::TurnEnded(TurnOutcome::Finished))]);
    // Only this process can tell what it said.
    assert_eq!(bench.told(), ["get_subagent_messages"]);
}

#[test]
fn one_that_is_followed_tells_what_it_did_and_goes_on_from_there() {
    let mut bench = handed();
    assert!(order(&mut bench, SubagentOrder::Follow).is_empty());
    let asks = ["set_subagent_subscription", "get_subagent_messages"];
    assert_eq!(bench.told(), asks, "what comes next before what was");
    // This is in what it answers, too.
    let early = json!([{ "type": "text", "text": "I read it." }]);
    assert!(bench.says(writes_at(20, early)).is_empty());

    let told = remembered(&news(bench.says(past())));
    let runs = told.iter().rev().find_map(|event| match event {
        Event::ToolStarted { call, .. } => Some(*call),
        _ => None,
    });
    assert_eq!(told[0], Event::Woke);
    let ended = of_it(json!({
        "type": "tool_execution_end", "toolCallId": "call_b165", "toolName": "bash",
        "result": { "content": [{ "type": "text", "text": "Tue Dec 22" }] }, "isError": false,
    }));
    let (call, output) = (runs.unwrap(), "Tue Dec 22".to_owned());
    let succeeded = true;
    assert_eq!(
        news(bench.says(ended)),
        [
            did(Event::ToolOutput { call, output }),
            did(Event::ToolEnded { call, succeeded })
        ]
    );

    // Each word once, though the message is ahead of what is new in it.
    let hm = json!({ "type": "thinking", "thinking": "Hm." });
    let mut told = Vec::new();
    for content in [
        json!([hm]),
        json!([hm, { "type": "text", "text": "The time" }]),
        json!([hm, { "type": "text", "text": "The time" }]),
        json!([hm, { "type": "text", "text": "The time is up." }]),
    ] {
        told.extend(news(bench.says(writes(content))));
    }
    assert_eq!(
        told,
        [
            did(Event::ThinkingChunk("Hm.".into())),
            did(Event::TextEnded),
            did(Event::TextChunk("The time".into())),
            did(Event::TextChunk(" is up.".into())),
        ]
    );

    order(&mut bench, SubagentOrder::Leave);
    assert_eq!(bench.told(), ["set_subagent_subscription"]);
    let content = json!([hm, { "type": "text", "text": "The time is up. So" }]);
    assert!(bench.says(writes(content)).is_empty());
}

#[test]
fn a_call_of_one_that_is_followed_is_never_held_back() {
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    bench.says(past());
    let args = json!({ "command": "make" });
    let began = news(bench.says(of_it(started("call_c1", "bash", args))));
    // The thread itself asks for each.
    assert!(matches!(&began[..], [News::Did(event)]
        if matches!(**event, Event::ToolStarted { call: CallId(_), .. })));
}

#[test]
fn what_one_said_is_there_when_its_process_is_not() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(lifecycle("started"));
    bench.says(result(&id, "completed"));
    // While it works the process stays, whatever the thread does.
    bench.now += 2 * RESTS;
    bench.omp.tidy(bench.now, &mut Vec::new());
    assert!(!bench.fake.ended(0));
    bench.says(lifecycle("completed"));
    assert!(bench.says(past()).is_empty(), "nobody looks");
    bench.now += RESTS;
    bench.omp.tidy(bench.now, &mut Vec::new());
    assert!(bench.fake.ended(0));

    let told = remembered(&order(&mut bench, SubagentOrder::Follow));
    let finished = Event::TurnEnded(TurnOutcome::Finished);
    assert_eq!((told.len(), told.last()), (6, Some(&finished)));
}

/// The ids of what it was sent.
fn ids(told: &[Line]) -> Vec<Value> {
    let ids = told.iter().map(|line| match line {
        Line::Json(line) => line["id"].clone(),
        Line::Prompt { .. } => panic!("no prompt goes to it"),
    });
    ids.collect()
}

#[test]
fn it_has_a_message_or_not_whichever_is_answered_first() {
    let mut bench = handed();
    bench.told();
    for text in ["First", "Second", "Third"] {
        assert!(order(&mut bench, SubagentOrder::Tell(text.into())).is_empty());
    }
    let sent = ids(&bench.fake.told());
    let refused = json!({
        "id": sent[1], "type": "response", "command": "steer_subagent", "success": false,
        "error": "Subagent not running: Reader",
    });
    let (text, why) = ("Second".into(), "Subagent not running: Reader".into());
    assert_eq!(news(bench.says(refused)), [News::Refused { text, why }]);
    let taken = json!({
        "id": sent[0], "type": "response", "command": "steer_subagent", "success": true,
    });
    assert_eq!(news(bench.says(taken)), [News::Told("First".into())]);
    // One nobody answers any more is given back.
    bench.fake.is_gone(0, "");
    let first = news(bench.events().drain(..1).collect());
    assert!(matches!(&first[..], [News::Refused { text, .. }] if text.as_str() == "Third"));
}

#[test]
fn one_that_is_stopped_ends_once_and_may_begin_again() {
    let mut bench = handed();
    bench.told();
    order(&mut bench, SubagentOrder::Stop);
    let cancel = json!({ "type": "cancel_subagent", "subagentId": READER });
    assert_eq!(bench.fake.told(), [Line::Json(cancel)]);
    assert!(bench.says(lifecycle("aborted")).is_empty());
    assert_eq!(news(bench.says(lifecycle("started"))), [News::Began]);
}

#[test]
fn one_ends_with_the_process_it_works_in_and_nobody_is_asked_for_its_past() {
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    bench.fake.is_gone(0, "Out of memory");
    let mut events = bench.events();
    let failed = |why: &'static str| Event::TurnEnded(TurnOutcome::Failed(why.into()));
    assert_eq!(events.pop(), Some(failed("Out of memory")));
    let told = news(events);
    assert_eq!(told[0], did(failed("Out of memory")));
    assert!(
        matches!(&told[1..], [News::Did(event)] if matches!(**event, Event::Remembered(Err(_))))
    );

    // Nor is a later process, which knows nothing of it.
    bench.prompt(setup());
    bench.fake.is_ready("acme/one");
    bench.events();
    bench.told();
    let again = order(&mut bench, SubagentOrder::Follow);
    assert_eq!(again, told[1..]);
    assert!(bench.told().is_empty());
}

#[test]
fn another_permission_says_that_it_ended_one() {
    let mut bench = handed();
    bench.prompt(TurnSetup {
        permission: Permission::Full,
        ..setup()
    });
    bench.fake.is_gone(0, "");
    let told = news(bench.events());
    assert!(matches!(&told[..], [News::Did(event)]
        if matches!(&**event, Event::TurnEnded(TurnOutcome::Failed(why)) if why.contains("permission"))));
}

/// Two calls at once, of which nothing is written down yet.
fn two_calls() -> Value {
    let mut past = past();
    let entries = past["data"]["entries"].as_array_mut().unwrap();
    entries.truncate(3);
    past
}

fn written_down(id: &str) -> Value {
    of_it(json!({ "type": "message_end", "message": {
        "role": "toolResult", "toolCallId": id, "toolName": "read", "isError": false,
        "timestamp": 30, "content": [{ "type": "text", "text": "alpha" }],
    } }))
}

/// How many calls ended in what is told.
fn ends(news: &[News]) -> usize {
    let ended = |news: &&News| {
        matches!(news, News::Did(event)
            if matches!(**event, Event::ToolEnded { succeeded: true, .. }))
    };
    news.iter().filter(ended).count()
}

#[test]
fn a_call_that_ended_before_it_was_followed_ends_as_that_is_written_down() {
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    bench.says(two_calls());
    assert_eq!(ends(&news(bench.says(written_down("call_93cf")))), 1);
    // One whose end is told ends then, and once.
    let result = json!({ "content": [{ "type": "text", "text": "Tue" }] });
    let told = news(bench.says(of_it(ended("call_b165", "bash", result))));
    assert_eq!(ends(&told), 1);
    assert!(bench.says(written_down("call_b165")).is_empty());
}

#[test]
fn a_call_its_past_has_begins_no_second_time() {
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    bench.says(two_calls());
    let args = json!({ "path": "a.txt" });
    let begins = of_it(started("call_93cf", "read", args));
    assert!(bench.says(begins).is_empty());
}

#[test]
fn what_it_does_while_its_past_is_read_goes_after_that_and_is_told_once() {
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    let result = json!({ "content": [{ "type": "text", "text": "alpha" }] });
    let text = |text: &str| json!([{ "type": "text", "text": text }]);
    for said in [
        // The past has the first two, and not what came after it was read.
        writes_at(20, text("Old")),
        of_it(started("call_93cf", "read", json!({ "path": "a.txt" }))),
        of_it(ended("call_93cf", "read", result.clone())),
        of_it(ended("call_b165", "bash", result)),
        writes_at(40, text("New")),
    ] {
        assert!(bench.says(said).is_empty());
    }
    let told = news(bench.says(past()));
    remembered(&told[..1]);
    assert_eq!(ends(&told), 1);
    assert_eq!(told.last(), Some(&did(Event::TextChunk("New".into()))));
    assert_eq!(told.len(), 4);
}

#[test]
fn a_message_of_the_users_ends_nothing_of_what_it_did() {
    let messages = json!([
        { "role": "user", "attribution": "agent", "timestamp": 10, "content": "Look" },
        { "role": "assistant", "timestamp": 20, "stopReason": "toolUse", "content": [] },
        { "role": "user", "attribution": "user", "steering": true, "timestamp": 30,
          "content": [{ "type": "text", "text": "Faster" }] },
    ]);
    let told = super::super::history::past(messages.as_array().unwrap(), FOLDER, 0, || 1);
    let text = "Faster".into();
    let at_30 = |past: &Past| {
        *past
            == Past::Prompt {
                at: 30,
                text: SharedString::clone(&text),
            }
    };
    assert!(at_30(&told.past[0]), "{:?}", told.past);
}

/// A message it wrote is whole.
fn wrote(at: i64, given: u64) -> Value {
    json!({
        "role": "assistant", "timestamp": at, "stopReason": "toolUse", "content": [],
        "usage": { "input": given, "output": 1 },
    })
}

fn given(events: &[Event]) -> u64 {
    let spent = events.iter().filter_map(|event| match event {
        Event::Spent(Spent { given, .. }) => Some(given),
        _ => None,
    });
    spent.sum()
}

#[test]
fn what_its_requests_took_is_told_once_whenever_it_is_followed() {
    let ends = |message: &Value| of_it(json!({ "type": "message_end", "message": message }));
    let task =
        json!({ "role": "user", "attribution": "agent", "timestamp": 10, "content": "Look" });
    let [first, second, third] = [wrote(20, 1), wrote(30, 10), wrote(40, 100)];
    let mut bench = handed();
    order(&mut bench, SubagentOrder::Follow);
    // The second is in what it answers, too, and the third is not.
    bench.says(ends(&second));
    bench.says(ends(&third));
    let mut told = news(bench.says(transcript(json!([task, first, second]))));
    let did = |news: Vec<News>| {
        let events = news.into_iter().filter_map(|news| match news {
            News::Did(event) => Some(*event),
            _ => None,
        });
        events.collect::<Vec<_>>()
    };
    let since = did(told.split_off(1));
    assert_eq!(given(&remembered(&told)), 11);
    assert_eq!(given(&since), 100);
    let last = wrote(50, 1_000);
    assert_eq!(given(&did(news(bench.says(ends(&last))))), 1_000);

    // Followed anew once it ended.
    order(&mut bench, SubagentOrder::Leave);
    bench.says(lifecycle("completed"));
    bench.says(transcript(json!([task, first, second, third, last])));
    let told = order(&mut bench, SubagentOrder::Follow);
    assert_eq!(given(&remembered(&told)), 1_111);
}

#[test]
fn one_that_is_woken_begins_a_turn_of_its_own_though_it_says_nothing_yet() {
    let task =
        json!({ "role": "user", "attribution": "agent", "timestamp": 10, "content": "Look" });
    let mut past = transcript(json!([task, answer(40, "Read.")]));
    let entries = past["data"]["entries"].as_array_mut().unwrap();
    entries.push(json!({
        "type": "custom_message", "customType": "irc:incoming", "attribution": "agent",
        "timestamp": "1970-01-01T00:00:00.090Z", "content": "Once more", "display": true,
    }));
    let mut later = past.clone();
    let entries = later["data"]["entries"].as_array_mut().unwrap();
    entries.push(json!({ "type": "message", "message": answer(95, "Again.") }));

    let finished = || Event::TurnEnded(TurnOutcome::Finished);
    let turns = |past| {
        let mut bench = handed();
        order(&mut bench, SubagentOrder::Follow);
        let told = news(bench.says(past));
        let [News::Did(event)] = &told[..] else {
            panic!("its past, not {told:?}");
        };
        let Event::Remembered(Ok(past)) = &**event else {
            panic!("its past, not {event:?}");
        };
        let bounds = past.iter().filter_map(|past| match past {
            Past::Event { at, event } if *event == Event::Woke || *event == finished() => {
                Some((*at, event.clone()))
            }
            _ => None,
        });
        bounds.collect::<Vec<_>>()
    };
    let told = |woke| [(10, Event::Woke), (40, finished()), (woke, Event::Woke)];
    assert_eq!(turns(past), told(90));
    // It works still, whatever it said last.
    assert_eq!(turns(later), told(95));
}
