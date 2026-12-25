//! What becomes of a conversation that Pi 1.10 kept, where something was cut
//! off in it or was out of the ordinary.

use serde_json::Value;

use crate::agent::{Event, Past, Spent, TurnOutcome};

fn past(kept: &str) -> Vec<Event> {
    let kept: Value = serde_json::from_str(kept).unwrap();
    let mut number = 0;
    let past = crate::pi::history::past(&kept, "/home/me/app", 0, || {
        number += 1;
        number
    });
    let events = past.into_iter().filter_map(|of| match of {
        Past::Event { event, .. } => Some(event),
        Past::Prompt { .. } | Past::Answered { .. } => None,
    });
    events.collect()
}

fn calls(past: &[Event]) -> usize {
    let begun = |event: &&Event| matches!(event, Event::ToolStarted { .. });
    past.iter().filter(begun).count()
}

#[test]
fn a_call_that_was_still_written_as_it_was_stopped_never_began() {
    let past = past(include_str!("kept/cut_off.json"));
    assert_eq!(calls(&past), 0);
    assert_eq!(past.last(), Some(&Event::TurnEnded(TurnOutcome::Stopped)));
}

#[test]
fn a_turn_that_was_stopped_as_it_waited_to_try_again_did_not_fail() {
    let past = past(include_str!("kept/retry.json"));
    assert_eq!(past, [Event::TurnEnded(TurnOutcome::Stopped)]);
}

#[test]
fn the_calls_of_a_script_are_no_rows() {
    let past = past(include_str!("kept/script.json"));
    assert_eq!(calls(&past), 1);
}

#[test]
fn what_a_tool_spent_and_what_was_spent_between_two_turns_counts() {
    let past = past(include_str!("kept/costs.json"));
    let mut all = Spent::default();
    for event in &past {
        if let Event::Spent(more) = event {
            all += *more;
        }
    }
    assert_eq!((all.given, all.written), (10_252, 2_042));
    assert_eq!(format!("{:.4}", all.cost), "2.0032");
}
