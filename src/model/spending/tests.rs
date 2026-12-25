use nsh_core::prelude::SharedString;

use super::*;
use crate::agent::{Agent, Command, Event, Past, Report, SideOrder, TurnOutcome};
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

const REACHED: Event = Event::LimitReached { spent: None };
/// The same of a question on the side.
fn on_the_side() -> Event {
    Event::Side(Box::new(REACHED))
}
const STOPPED: [Event; 2] = [REACHED, Event::TurnEnded(TurnOutcome::Stopped)];
/// What is told at a dollar.
const AT_ONE: Told = Told::Reached {
    stop: 1.0,
    raise: Some(2.0),
};

#[test]
fn at_its_limit_a_thread_says_so_and_sends_nothing_until_it_may_cost_more() {
    let mut model = limited();
    tell(&mut model, STOPPED);
    assert_eq!(told(&model, BUSY), Some(AT_ONE));
    assert!(model.threads[&BUSY].status.failed(), "it needs a look");
    assert!(says(&mut model, "Two").is_empty());

    // It is so in the next run too, and what waited is typed again.
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let again = Model::new(model.settings.clone(), &work, 0, None);
    assert_eq!(told(&again, BUSY), Some(AT_ONE));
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
    tell(&mut model, [Event::NotTaken, REACHED]);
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
    tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
    let limits = Limits {
        warn: Some(0.5),
        ..at(1.0)
    };
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, limits));
    says(&mut model, "Two");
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
    assert_eq!(told(&model, BUSY), Some(AT_ONE));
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
    tell(&mut model, [on_the_side()]);
    assert!(model.threads[&BUSY].status.failed(), "it needs a look");
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert!(!model.threads[&BUSY].status.failed());
}

#[test]
fn a_limit_that_is_reached_beside_a_turn_does_not_end_it() {
    let mut model = limited();
    model.threads.get_mut(&BUSY).unwrap().session = Some("kept".into());
    // At three seconds, and the turn goes on until ten.
    let effects = tell(&mut model, [on_the_side()]).effects;
    assert!(effects.contains(&Effect::SaveWork));
    assert_eq!(told(&model, BUSY), Some(AT_ONE));
    assert!(model.threads[&BUSY].status.in_turn());
    update(
        &mut model,
        10_000,
        Message::Threads(ThreadMessage::Stopped(BUSY)),
    );
    let took = |model: &Model| {
        let last = model.threads[&BUSY].conversation.last();
        match last.expect("it has a row").1.kind {
            EntryKind::TurnEnd { took, .. } => took,
            _ => panic!("the turn is over"),
        }
    };
    assert_eq!(took(&model), 8_000);

    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let mut again = Model::new(model.settings.clone(), &work, 0, None);
    threads(&mut again, ThreadMessage::Shown(BUSY));
    let past = vec![
        Past::Prompt {
            at: 2_000,
            text: "One".into(),
        },
        Past::Event {
            at: 10_000,
            event: Event::TurnEnded(TurnOutcome::Stopped),
        },
    ];
    tell(&mut again, [Event::Remembered(Ok(past))]);
    assert_eq!(took(&again), 8_000);
}

#[test]
fn a_turn_that_fails_after_a_stop_at_an_old_limit_gives_back_what_waits() {
    let mut model = limited();
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(50.0)));
    tell(&mut model, [REACHED]);
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert_eq!(says(&mut model, "Two"), [("Two".into(), at(50.0))]);
    threads(
        &mut model,
        ThreadMessage::DraftChanged(BUSY, "Three".into()),
    );
    threads(&mut model, ThreadMessage::SentOther(BUSY));
    let failed = Event::TurnEnded(TurnOutcome::Failed("It broke.".into()));
    assert!(sent(tell(&mut model, [failed])).is_empty());
    assert_eq!(select::unsent(&model, BUSY), "Three");
}

#[test]
fn a_limit_that_is_not_so_any_more_only_ends_the_turn() {
    // Raised while the turn goes on, which its process knows nothing of.
    let mut model = limited();
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(50.0)));
    threads(&mut model, ThreadMessage::SentOther(BUSY));
    assert!(says(&mut model, "Two").is_empty(), "it waits for the end");
    tell(&mut model, [Event::LimitNear]);
    let after = tell(&mut model, STOPPED);
    assert_eq!(told(&model, BUSY), None);
    assert_eq!(sent(after), [("Two".into(), at(50.0))]);

    // One that was refused goes out again.
    let mut model = limited();
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(50.0)));
    let after = tell(&mut model, [Event::NotTaken, REACHED]);
    assert_eq!(told(&model, BUSY), None);
    assert_eq!(sent(after), [("One".into(), at(50.0))]);
}

#[test]
fn a_question_on_the_side_has_the_limit_that_was_raised_unless_something_works() {
    let asked = |model: &mut Model| {
        threads(model, ThreadMessage::DraftChanged(BUSY, "/btw Why?".into()));
        threads(model, ThreadMessage::Sent(BUSY));
        let past = Event::Side(Box::new(Event::Remembered(Ok(Vec::new()))));
        let effects = tell(model, [past]).effects.into_iter();
        let mut limits = effects.filter_map(|effect| match effect {
            Effect::Order(order) => match order.command {
                Command::Side(SideOrder::Ask { setup, .. }) => Some(setup.limits),
                _ => None,
            },
            _ => None,
        });
        limits.next().expect("it is asked")
    };
    let mut model = limited();
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert_eq!(asked(&mut model), at(1.0), "the turn is not to be cut");

    let mut model = limited();
    tell(&mut model, STOPPED);
    threads(&mut model, ThreadMessage::LimitsChosen(BUSY, at(2.0)));
    assert_eq!(asked(&mut model), at(2.0));
    tell(&mut model, [on_the_side()]);
    let raise = Some(4.0);
    assert_eq!(told(&model, BUSY), Some(Told::Reached { stop: 2.0, raise }));
}

#[test]
fn a_raise_is_over_what_was_spent_and_no_more_than_a_limit_can_be() {
    assert_eq!(raised(1.0, Some(9.0)), Some(16.0));
    assert_eq!(raised(1.0, None), Some(2.0));
    assert_eq!(raised(600_000.0, None), None);
}

#[test]
fn an_agent_that_woke_only_to_be_stopped_leaves_no_row() {
    let mut model = limited();
    tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
    let rows = model.threads[&BUSY].conversation.len();
    let events = [Event::Woke].into_iter().chain(STOPPED);
    tell(&mut model, events);
    assert_eq!(model.threads[&BUSY].conversation.len(), rows);
    assert_eq!(told(&model, BUSY), Some(AT_ONE));
    assert!(model.threads[&BUSY].status.failed());
}
