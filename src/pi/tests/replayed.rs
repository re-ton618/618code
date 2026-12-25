//! Whole sessions as Pi 1.10 had them, played to the app, which is then started
//! again ([`crate::testing::replay`]).

use crate::agent::Agent;
use crate::testing::replay::replay;

#[test]
fn a_session_has_the_same_rows_and_figures_after_a_restart() {
    let session = replay(Agent::Pi, include_str!("session.jsonl"));
    session.is_kept();
    for row in [
        "lines: Some((2, 3))",
        "println!(\\\"2\\\")",
        "Command exited with code 3",
        "\"hi\\n\" Stopped",
        "user /greet Bob",
        "user /go",
        "said blue",
    ] {
        assert!(session.has(row), "{row}: {:#?}", session.live);
    }
    // What was stopped took no longer than until then.
    let stopped = session.live.iter();
    let stopped = stopped.filter(|(says, _)| says.starts_with("Stopped"));
    assert_eq!(stopped.count(), 2);
}

#[test]
fn room_that_pi_makes_in_the_middle_of_a_turn_is_a_row_of_it() {
    let session = replay(Agent::Pi, include_str!("room.jsonl"));
    session.is_kept();
    let made = session.live.iter();
    let made = made.filter(|(says, _)| says.starts_with("MadeRoom"));
    assert_eq!(made.count(), 1);
    // The summary cost something too.
    assert!(session.live.last().unwrap().0.starts_with("Finished"));
}

#[test]
fn what_steers_a_turn_stands_where_pi_took_it_after_a_restart_too() {
    let session = replay(Agent::Pi, include_str!("steered.jsonl"));
    session.is_kept();
    assert!(
        !session.has("fig") && !session.has("Say date"),
        "{:#?}",
        session.live
    );
    assert_eq!(session.typed, "Say melon.\n\nSay date.\n\nSay lemon.");
}
