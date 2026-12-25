//! What becomes of a message for the turn that runs, where a whole session
//! ([`super::replayed`]) does not come to it. The frames are as Pi sent them.

use super::*;
use crate::agent::SteerId;

const ONE: SteerId = SteerId(1);

/// A turn into which "One" is on its way, and the id of that prompt.
fn steered() -> (Bench, String) {
    let mut bench = Bench::working();
    let said = json!({ "role": "user", "content": "Go", "timestamp": 1_000 });
    bench.says(json!({ "type": "message_end", "message": said }));
    assert!(steer(&mut bench).is_empty());
    let id = Fake::prompt(&bench.fake.told()).expect("it goes out at once");
    (bench, id)
}

fn steer(bench: &mut Bench) -> Vec<Event> {
    bench.order(Command::Steer {
        message: ONE,
        text: "One".into(),
        files: Vec::new(),
    })
}

fn one() -> Value {
    let said = json!({ "role": "user", "content": "One", "timestamp": 2_000 });
    json!({ "type": "message_end", "message": said })
}

fn cleared(queued: &[&str]) -> Value {
    json!({
        "id": "clear", "type": "response", "command": "clear_queue", "success": true,
        "data": { "steering": queued, "followUp": [] },
    })
}

fn stopped() -> Value {
    json!({ "id": "stop", "type": "response", "command": "abort", "success": true })
}

#[test]
fn one_that_was_queued_only_after_the_stop_is_said_if_pi_took_it() {
    for taken in [true, false] {
        let (mut bench, id) = steered();
        assert!(bench.order(Command::Stop).is_empty());
        assert_eq!(bench.told(), ["clear_queue", "abort"]);
        assert!(bench.says(cleared(&[])).is_empty());
        assert!(bench.answers(&id, "queued").is_empty());
        // Or Pi would go on with it.
        assert_eq!(bench.told(), ["clear_queue"]);
        if taken {
            assert_eq!(bench.says(one()), [Event::Steered(ONE)]);
        }
        bench.says(json!({ "type": "agent_settled", "aborted": true }));
        assert!(bench.says(stopped()).is_empty());
        let queued = if taken { &[][..] } else { &["One"] };
        let mut told = Vec::new();
        if !taken {
            told.push(Event::NotSteered(ONE));
        }
        told.extend(ended(TurnOutcome::Stopped));
        assert_eq!(bench.says(cleared(queued)), told);
        // It rests: the next message goes out.
        bench.prompt("Next", setup());
        assert_eq!(bench.told(), ["prompt Next"]);
    }
}

#[test]
fn one_that_begins_a_turn_after_the_stop_is_stopped_too() {
    let (mut bench, id) = steered();
    bench.settles();
    bench.order(Command::Stop);
    bench.told();
    assert!(bench.says(stopped()).is_empty());
    assert!(bench.says(cleared(&[])).is_empty());
    let mut began = ended(TurnOutcome::Finished);
    began.push(Event::Steered(ONE));
    assert_eq!(bench.answers(&id, "started"), began);
    assert_eq!(bench.told(), ["abort"]);
    assert_eq!(bench.says(stopped()), ended(TurnOutcome::Stopped));
}

#[test]
fn what_pi_refuses_or_has_no_agent_for_is_not_taken() {
    let (mut bench, id) = steered();
    let why = "Cannot submit a prompt while compaction is in progress.";
    let refused = json!({
        "id": id, "type": "response", "command": "prompt", "success": false, "error": why,
    });
    assert_eq!(bench.says(refused), [Event::NotSteered(ONE)]);
    assert_eq!(bench.settles(), ended(TurnOutcome::Finished));

    for command in ["/askme", "/compact"] {
        let (mut bench, _) = match command {
            "/compact" => {
                let mut bench = Bench::working();
                bench.settles();
                bench.prompt(command, setup());
                (bench, String::new())
            }
            _ => Bench::sent(command),
        };
        assert_eq!(steer(&mut bench), [Event::NotSteered(ONE)], "{command}");
    }
}

#[test]
fn a_process_that_goes_has_not_taken_it() {
    let (mut bench, _) = steered();
    bench.fake.is_gone(0, "It broke");
    let mut told = vec![Event::NotSteered(ONE)];
    told.extend(failed("It broke"));
    assert_eq!(bench.events(), told);
}

#[test]
fn one_that_was_not_answered_as_it_was_stopped_twice_is_not_gone_on_with() {
    for (answer, then) in [("started", "abort"), ("queued", "clear_queue")] {
        let (mut bench, id) = steered();
        bench.order(Command::Stop);
        bench.order(Command::Stop);
        bench.told();
        bench.says(cleared(&[]));
        bench.says(json!({ "type": "agent_settled", "aborted": true }));
        bench.says(stopped());
        assert!(bench.answers(&id, answer).is_empty());
        assert_eq!(bench.told(), [then], "{answer}");
        if answer == "started" {
            assert!(bench.says(json!({ "type": "agent_start" })).is_empty());
        }
    }
}

/// As it is where an extension takes its time over what was typed.
#[test]
fn a_message_that_pi_took_only_after_two_stops_is_not_gone_on_with() {
    let (mut bench, id) = Bench::sent("Go");
    steer(&mut bench);
    let one = Fake::prompt(&bench.fake.told()).expect("it goes out at once");
    bench.order(Command::Stop);
    bench.order(Command::Stop);
    // One stop is enough, as long as Pi has not begun.
    assert_eq!(bench.told(), ["clear_queue", "abort"]);
    bench.says(cleared(&[]));
    bench.says(stopped());
    bench.prompt("Next", setup());
    assert!(bench.told().is_empty(), "the next one waits");
    assert!(bench.answers(&id, "started").is_empty());
    assert_eq!(bench.told(), ["abort"]);
    let began = bench.says(json!({ "type": "agent_start" }));
    assert_eq!(began, [Event::SessionNamed("s-1".into())]);
    bench.says(json!({ "type": "agent_settled", "aborted": true }));
    bench.says(stopped());
    assert_eq!(bench.told(), ["prompt Next"]);
    // Nor does the next turn take the other one in.
    bench.answers(&one, "queued");
    assert_eq!(bench.told(), ["clear_queue"]);
}

#[test]
fn what_is_on_its_way_as_the_app_ends_is_not_left_to_pi() {
    let (bench, _) = steered();
    bench.told();
    bench.pi.quits();
    assert_eq!(bench.told(), ["clear_queue"]);
    // One that has none is let be.
    let bench = Bench::working();
    bench.told();
    bench.pi.quits();
    assert!(bench.told().is_empty());
}
