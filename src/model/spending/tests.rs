use nsh_core::prelude::SharedString;

use super::*;
use crate::agent::{Agent, Command, Event, Past, Report, TurnOutcome};
use crate::model::conversation::EntryKind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Outcome, select, update};
use crate::testing::world;

/// One that works.
const BUSY: ThreadId = ThreadId(1);

fn threads(model: &mut Model, message: ThreadMessage) -> Outcome {
    update(model, 2_000, Message::Threads(message))
}

fn tell(model: &mut Model, events: impl IntoIterator<Item = Event>) -> Outcome {
    let report = |event| Report {
        thread: BUSY,
        at: 3_000,
        event,
    };
    let reports = events.into_iter().map(report).collect();
    update(model, 3_000, Message::Agents(reports))
}

/// The messages that go out, and what each may cost.
fn sent(outcome: Outcome) -> Vec<(SharedString, Limits)> {
    let effects = outcome.effects.into_iter();
    let sent = effects.filter_map(|effect| match effect {
        Effect::Order(order) => match order.command {
            Command::Prompt { text, setup, .. } => Some((text, setup.limits)),
            _ => None,
        },
        _ => None,
    });
    sent.collect()
}

fn says(model: &mut Model, text: &str) -> Vec<(SharedString, Limits)> {
    threads(model, ThreadMessage::DraftChanged(BUSY, text.into()));
    sent(threads(model, ThreadMessage::Sent(BUSY)))
}

fn at(stop: f64) -> Limits {
    Limits {
        warn: None,
        stop: Some(stop),
    }
}

/// It works, and may cost a dollar.
fn limited() -> Model {
    let mut model = world();
    tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(1.0)));
    assert_eq!(says(&mut model, "One"), [("One".into(), at(1.0))]);
    model
}

const STOPPED: [Event; 2] = [Event::LimitReached, Event::TurnEnded(TurnOutcome::Stopped)];

#[test]
fn at_its_limit_a_thread_says_so_and_sends_nothing_until_it_may_cost_more() {
    let mut model = limited();
    tell(&mut model, STOPPED);
    assert_eq!(told(&model, BUSY), Some(Told::Reached { stop: 1.0 }));
    assert!(model.threads[&BUSY].status.failed(), "it needs a look");
    assert!(says(&mut model, "Two").is_empty());

    // It is so in the next run too, and what waited is typed again.
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let again = Model::new(model.settings.clone(), &work, 0, None);
    assert_eq!(told(&again, BUSY), Some(Told::Reached { stop: 1.0 }));
    assert!(again.threads[&BUSY].status.failed());
    assert_eq!(select::unsent(&again, BUSY), "Two");

    let raised = threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert_eq!(sent(raised), [("Two".into(), at(2.0))]);
    assert_eq!(told(&model, BUSY), None);
}

#[test]
fn a_message_that_was_refused_waits_and_was_never_said() {
    let mut model = limited();
    let before = model.threads[&BUSY].conversation.len() - 1;
    let events = [Event::NotTaken].into_iter().chain(STOPPED);
    tell(&mut model, events);
    let thread = &model.threads[&BUSY];
    assert_eq!(thread.conversation.len(), before);
    let last = thread.conversation.last().unwrap().1;
    assert!(matches!(last.kind, EntryKind::TurnEnd { .. }));
    let raised = threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert_eq!(sent(raised), [("One".into(), at(2.0))]);
}

#[test]
fn a_warning_can_be_put_away_and_a_stop_cannot() {
    let mut model = limited();
    let limits = Limits {
        warn: Some(0.5),
        ..at(1.0)
    };
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, limits));
    tell(&mut model, [Event::LimitNear]);
    let near = Told::Near {
        warn: 0.5,
        stop: Some(1.0),
    };
    assert_eq!(told(&model, BUSY), Some(near));
    threads(&mut model, ThreadMessage::LimitPutAway(BUSY));
    assert_eq!(told(&model, BUSY), None);
    tell(&mut model, STOPPED);
    threads(&mut model, ThreadMessage::LimitPutAway(BUSY));
    assert_eq!(told(&model, BUSY), Some(Told::Reached { stop: 1.0 }));
}

#[test]
fn an_agent_that_knows_no_limit_is_given_none() {
    let mut model = limited();
    tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
    model.desk_mut(BUSY).unwrap().setup.agent = Agent::Pi;
    assert_eq!(says(&mut model, "Two"), [("Two".into(), Limits::default())]);
}

#[test]
fn a_turn_the_limit_ended_did_not_go_on_until_the_thread_was_used_again() {
    let mut model = limited();
    model.threads.get_mut(&BUSY).unwrap().session = Some("kept".into());
    // At three seconds.
    tell(&mut model, STOPPED);
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let mut again = Model::new(model.settings.clone(), &work, 0, None);
    threads(&mut again, ThreadMessage::Shown(BUSY));
    let said = |at| Past::Prompt {
        at,
        text: "One".into(),
    };
    let ended = |at| Past::Event {
        at,
        event: Event::TurnEnded(TurnOutcome::Stopped),
    };
    let past = vec![said(100), ended(900), said(2_000), ended(80_000)];
    tell(&mut again, [Event::Remembered(Ok(past))]);
    let entries = again.threads[&BUSY].conversation.iter();
    let took = entries.filter_map(|(_, entry)| match entry.kind {
        EntryKind::TurnEnd { took, .. } => Some(took),
        _ => None,
    });
    assert_eq!(took.collect::<Vec<_>>(), [800, 1_000]);
    assert!(again.threads[&BUSY].status.failed());
}

#[test]
fn a_limit_that_is_reached_beside_the_thread_holds_at_once() {
    let mut model = limited();
    tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
    tell(&mut model, [Event::LimitReached]);
    assert!(model.threads[&BUSY].status.failed(), "it needs a look");
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert!(!model.threads[&BUSY].status.failed());
}
