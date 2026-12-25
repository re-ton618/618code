//! A whole session as OMP 19.8 had it, played to the app, which is then started
//! again ([`crate::testing::replay`]).

use crate::agent::Agent;
use crate::testing::replay::{replay, replay_side};

#[test]
fn what_steers_a_turn_stands_where_omp_took_it_after_a_restart_too() {
    let session = replay(Agent::Omp, include_str!("steered.jsonl"));
    session.is_kept();
    for (row, there) in [
        ("user The word pear", true),
        ("fig", false),
        ("user /skill:tiny and kiwi", true),
        ("user Say date.", true),
        ("lemon", false),
        ("melon", false),
    ] {
        assert_eq!(session.has(row), there, "{row}: {:#?}", session.live);
    }
    assert_eq!(session.typed, "Say melon.\n\nSay lemon.");
}

#[test]
fn a_turn_was_as_fast_after_a_restart_and_a_request_that_was_stopped_tells_nothing() {
    let session = replay(Agent::Omp, include_str!("figures.jsonl"));
    session.is_kept();
    // One with two calls of tools, one that was stopped in its second request,
    // and one that is an answer alone.
    let requests = [("Finished", 3), ("Stopped", 1), ("Finished", 1)];
    let ends = session.live.iter().map(|(says, _)| says);
    let ends: Vec<_> = ends.filter(|says| says.contains("Spent {")).collect();
    assert_eq!(ends.len(), requests.len());
    for (says, (outcome, requests)) in ends.into_iter().zip(requests) {
        let told = says.matches(&format!("count: {requests} }}")).count();
        assert!(says.starts_with(outcome) && told == 2, "{says}");
    }
}

#[test]
fn what_was_asked_on_the_side_is_there_after_a_restart_and_never_in_the_thread() {
    let session = replay_side(include_str!("asked_on_side.jsonl"));
    session.is_kept();
    let asked = session
        .live
        .iter()
        .filter(|(row, _)| row.starts_with("user "));
    assert_eq!(asked.count(), 5);
    let stopped = session
        .live
        .iter()
        .filter(|(row, _)| row.starts_with("Stopped"));
    assert_eq!(stopped.count(), 1);
    assert_eq!(session.typed, "");
}
