use nsh_core::prelude::{SharedString, Size, px};

use super::*;
use crate::agent::{
    CallId, Effort, Event, Limits, Permission, Question, Report, RequestId, Slash, Slashes, Tool,
    TurnOutcome,
};
use crate::model::conversation::EntryKind;
use crate::model::field::{Field, Message as FieldMessage};
use crate::model::keybinds::Action;
use crate::model::pasted::Paste;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Outcome, WindowId, update};
use crate::testing::world;

/// One that works, and one that asks something.
const BUSY: ThreadId = ThreadId(1);
const ASKS: ThreadId = ThreadId(4);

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

/// What the agent is told.
fn orders(outcome: Outcome) -> Vec<Command> {
    let effects = outcome.effects.into_iter();
    let orders = effects.filter_map(|effect| match effect {
        Effect::Order(order) => Some(order.command),
        _ => None,
    });
    orders.collect()
}

fn types(model: &mut Model, text: &str) {
    threads(model, ThreadMessage::DraftChanged(BUSY, text.into()));
}

fn says(model: &mut Model, text: &str) -> Vec<Command> {
    types(model, text);
    orders(threads(model, ThreadMessage::Sent(BUSY)))
}

/// Steers with it, and gives its name.
fn steers(model: &mut Model, says_it: &str) -> SteerId {
    match &says(model, says_it)[..] {
        [Command::Steer { message, text, .. }] if text.as_str() == says_it => *message,
        other => panic!("it steers, and not {other:?}"),
    }
}

fn prompt(orders: &[Command]) -> &str {
    match orders {
        [Command::Prompt { text, .. }] => text,
        other => panic!("it begins a turn, and not {other:?}"),
    }
}

fn runs(number: u32) -> [Event; 2] {
    let call = CallId(number);
    let tool = Tool::Command {
        line: "make".into(),
    };
    let ended = Event::ToolEnded {
        call,
        succeeded: true,
    };
    [Event::ToolStarted { call, tool }, ended]
}

/// The last rows of the conversation, in a word each.
fn last(model: &Model, count: usize) -> Vec<String> {
    let entries = model.threads[&BUSY].conversation.iter().rev().take(count);
    let mut rows: Vec<String> = entries
        .map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, .. } => text.to_string(),
            EntryKind::Tool(_) => "tool".into(),
            EntryKind::Assistant { text, .. } => format!("says {text}"),
            EntryKind::TurnEnd { outcome, .. } => format!("{outcome:?}"),
            _ => "other".into(),
        })
        .collect();
    rows.reverse();
    rows
}

fn draft(model: &Model) -> String {
    model.threads[&BUSY].desk.draft.whole().into_owned()
}

const FINISHED: Event = Event::TurnEnded(TurnOutcome::Finished);
const STOPPED: Event = Event::TurnEnded(TurnOutcome::Stopped);

#[test]
fn a_message_that_steers_stands_where_the_agent_took_it() {
    let mut model = world();
    let turns = model.threads[&BUSY].conversation.turns().len();
    let message = steers(&mut model, "The docs too");
    assert_eq!(draft(&model), "");
    // Until then it is no part of the conversation.
    tell(&mut model, runs(9_001));
    assert_eq!(last(&model, 1), ["tool"]);
    assert_eq!(model.threads[&BUSY].steered.len(), 1);

    tell(&mut model, [Event::Steered(message)]);
    tell(&mut model, runs(9_002));
    tell(
        &mut model,
        [Event::TextChunk("Done".into()), Event::TextEnded, FINISHED],
    );
    let rows = ["tool", "The docs too", "tool", "says Done", "Finished"];
    assert_eq!(last(&model, 5), rows);
    // It is all one turn, which was told of once.
    let thread = &model.threads[&BUSY];
    assert_eq!(thread.conversation.turns().len(), turns + 1);
    assert!(thread.steered.is_empty() && thread.queue.is_empty());
}

#[test]
fn a_stop_gives_back_what_the_agent_did_not_take_and_only_that() {
    let mut model = world();
    let taken = steers(&mut model, "One");
    let log = "line\n".repeat(20);
    let desk = &mut model.threads.get_mut(&BUSY).unwrap().desk;
    desk.draft = Draft {
        text: "Two: \u{24f5}".into(),
        files: vec!["/tmp/a.log".into()],
        pastes: vec![Paste::new('\u{24f5}', log.clone().into())],
        ..Draft::default()
    };
    let sent = orders(threads(&mut model, ThreadMessage::Sent(BUSY)));
    let [Command::Steer { message, .. }] = sent[..] else {
        panic!("{sent:?}");
    };
    threads(
        &mut model,
        ThreadMessage::DraftChanged(BUSY, "Three".into()),
    );
    orders(threads(&mut model, ThreadMessage::SentOther(BUSY)));
    types(&mut model, "Four");

    let stopped = threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert_eq!(orders(stopped), [Command::Stop]);
    // It may have been taken: that is not known before the agent says so.
    assert!(model.threads[&BUSY].status.in_turn());
    assert_eq!(draft(&model), "Three\n\nFour");
    let end = [Event::Steered(taken), Event::NotSteered(message), STOPPED];
    assert!(orders(tell(&mut model, end)).is_empty());
    assert_eq!(last(&model, 2), ["One", "Stopped"]);
    assert_eq!(draft(&model), format!("Two: {log}\n\nThree\n\nFour"));
    let thread = &model.threads[&BUSY];
    assert_eq!(
        thread.desk.draft.files,
        ["/tmp/a.log"].map(SharedString::from)
    );
    assert!(thread.steered.is_empty() && !thread.stopping);
    assert_eq!(prompt(&says(&mut model, "Go on")), "Go on");
}

#[test]
fn what_is_sent_after_a_stop_begins_the_next_turn() {
    let mut model = world();
    let message = steers(&mut model, "One");
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert!(says(&mut model, "Something else").is_empty());
    let next = orders(tell(&mut model, [Event::NotSteered(message), STOPPED]));
    assert_eq!(prompt(&next), "Something else");
    assert_eq!(draft(&model), "One");
}

#[test]
fn stopped_once_more_it_ends_at_once() {
    let mut model = world();
    let message = steers(&mut model, "One");
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert!(!model.threads[&BUSY].status.in_turn());
    assert_eq!(draft(&model), "One");
    // What is still told of it changes nothing.
    let rows = model.threads[&BUSY].conversation.len();
    tell(&mut model, [Event::NotSteered(message), STOPPED]);
    assert_eq!(model.threads[&BUSY].conversation.len(), rows);
    assert_eq!(draft(&model), "One");
    let sent = threads(&mut model, ThreadMessage::Sent(BUSY));
    assert_eq!(prompt(&orders(sent)), "One");
}

#[test]
fn a_turn_that_ends_in_the_moment_goes_on_with_the_message_as_the_next() {
    let mut model = world();
    let message = steers(&mut model, "One");
    types(&mut model, "Two");
    threads(&mut model, ThreadMessage::SentOther(BUSY));
    // What was queued does not go out beside it.
    assert!(orders(tell(&mut model, [FINISHED])).is_empty());
    assert!(orders(tell(&mut model, [Event::Steered(message)])).is_empty());
    assert_eq!(last(&model, 2), ["Finished", "One"]);
    assert_eq!(model.threads[&BUSY].status, Status::Running);
    assert_eq!(prompt(&orders(tell(&mut model, [FINISHED]))), "Two");

    // It ended for good, and the agent did not take it: then the app sends it.
    let message = steers(&mut model, "Three");
    let next = orders(tell(&mut model, [FINISHED, Event::NotSteered(message)]));
    assert_eq!(prompt(&next), "Three");
}

#[test]
fn a_stop_as_the_turn_ended_stops_the_one_the_message_begins() {
    let mut model = world();
    let message = steers(&mut model, "One");
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    tell(&mut model, [FINISHED, Event::Steered(message)]);
    assert!(model.threads[&BUSY].status.in_turn());
    tell(&mut model, [STOPPED]);
    assert_eq!(last(&model, 3), ["Finished", "One", "Stopped"]);
    assert_eq!(draft(&model), "");
    assert!(!model.threads[&BUSY].stopping);
}

#[test]
fn what_the_agent_does_not_take_waits_among_the_others_as_it_was_sent() {
    let mut model = world();
    let first = steers(&mut model, "One");
    let second = steers(&mut model, "Two");
    types(&mut model, "Three");
    threads(&mut model, ThreadMessage::SentOther(BUSY));
    tell(&mut model, [second, first].map(Event::NotSteered));
    let queue = model.threads[&BUSY].queue.iter();
    let queue: Vec<_> = queue.map(|of| of.draft.text.as_str()).collect();
    assert_eq!(queue, ["One", "Two", "Three"]);
    // One that failed gives all back.
    tell(
        &mut model,
        [Event::TurnEnded(TurnOutcome::Failed("No".into()))],
    );
    assert_eq!(draft(&model), "One\n\nTwo\n\nThree");
}

#[test]
fn a_message_that_is_taken_back_is_not_sent_unless_the_agent_has_it() {
    for has_it in [false, true] {
        let mut model = world();
        let message = steers(&mut model, "One");
        let back = threads(&mut model, ThreadMessage::TakenBack(BUSY, message.0));
        assert_eq!(orders(back), [Command::TakeBack(message)]);
        // Once is enough, and until it is known it is still there.
        let back = threads(&mut model, ThreadMessage::TakenBack(BUSY, message.0));
        assert!(orders(back).is_empty());
        assert_eq!(model.threads[&BUSY].steered.len(), 1);
        tell(
            &mut model,
            [if has_it {
                Event::Steered(message)
            } else {
                Event::NotSteered(message)
            }],
        );
        let thread = &model.threads[&BUSY];
        assert!(thread.steered.is_empty() && thread.queue.is_empty());
        assert_eq!(last(&model, 1)[0] == "One", has_it);
    }
}

#[test]
fn what_the_turn_cannot_take_waits_for_its_end() {
    let queues = |change: &dyn Fn(&mut Model), text: &str| {
        let mut model = world();
        change(&mut model);
        assert!(says(&mut model, text).is_empty(), "{text}");
        assert_eq!(model.threads[&BUSY].queue.len(), 1, "{text}");
    };
    let choose = |message: ThreadMessage| {
        move |model: &mut Model| {
            threads(model, message.clone());
        }
    };
    let none = |_: &mut Model| {};
    queues(&none, "/compact");
    queues(&none, "/unknown thing");
    let queue = |model: &mut Model| model.settings.sending = Sending::Queue;
    queues(&queue, "One");
    // It goes on with what it has.
    let runs = |model: &mut Model| {
        let thread = model.threads.get_mut(&BUSY).unwrap();
        thread.runs_with = Some((Permission::Ask, Limits::default()));
        thread.runs_on = Some(("anthropic/opus".into(), Effort::Medium));
    };
    for message in [
        ThreadMessage::PermissionChosen(BUSY, Permission::Full),
        ThreadMessage::EffortChosen(BUSY, Effort::High),
        ThreadMessage::ModelChosen(BUSY, "anthropic/sonnet".into()),
    ] {
        let chosen = choose(message);
        let both = |model: &mut Model| {
            runs(model);
            chosen(model);
        };
        queues(&both, "One");
    }

    // A path is no command, and a skill is for the model.
    for text in ["/tmp/a.log is empty", "/skill:omarchy do it"] {
        steers(&mut world(), text);
    }
    let mut model = world();
    runs(&mut model);
    steers(&mut model, "One");
    // An answer is one still.
    let mut model = world();
    threads(&mut model, ThreadMessage::DraftChanged(ASKS, "Red".into()));
    let sent = orders(threads(&mut model, ThreadMessage::Sent(ASKS)));
    assert!(matches!(sent[..], [Command::Reply { .. }]), "{sent:?}");
}

#[test]
fn a_message_goes_the_other_way_and_one_that_waits_goes_after_all() {
    let mut model = world();
    types(&mut model, "One");
    assert!(orders(threads(&mut model, ThreadMessage::SentOther(BUSY))).is_empty());
    let number = model.threads[&BUSY].queue[0].id;
    assert!(queued_can_steer(&model, BUSY, number));
    let sent = orders(threads(
        &mut model,
        ThreadMessage::QueuedSteered(BUSY, number),
    ));
    assert!(matches!(sent[..], [Command::Steer { message, .. }] if message.0 == number));
    assert!(model.threads[&BUSY].queue.is_empty());

    model.settings.sending = Sending::Queue;
    assert_eq!(ways(&model, BUSY), [Sending::Queue, Sending::Steer]);
    types(&mut model, "Two");
    let sent = orders(threads(&mut model, ThreadMessage::SentOther(BUSY)));
    assert!(matches!(sent[..], [Command::Steer { .. }]));
    // At rest there is one way.
    assert!(ways(&model, ThreadId(8)).is_empty());
}

#[test]
fn a_command_of_the_apps_own_neither_steers_nor_waits() {
    let mut model = world();
    let skill = Slash {
        name: "skill:tidy".into(),
        about: "Does it".into(),
        takes: SharedString::default(),
        skill: true,
    };
    let offered = vec![skill];
    tell(&mut model, [Event::Slashes(Slashes { offered })]);
    for own in ["/btw Why?", "/new Go on", "/stop", "/effort low"] {
        types(&mut model, own);
        assert!(ways(&model, BUSY).is_empty(), "{own}");
    }
    // One of the agent's waits, and what only begins so is a message.
    types(&mut model, "/compact");
    assert_eq!(ways(&model, BUSY), [Sending::Queue]);
    types(&mut model, "/etc/hosts is wrong");
    assert_eq!(ways(&model, BUSY).len(), 2);
    // A skill goes to the agent, as the cell says it does.
    for (sending, steers) in [(Sending::Steer, true), (Sending::Queue, false)] {
        model.settings.sending = sending;
        types(&mut model, "/skill tidy src");
        assert_eq!(ways(&model, BUSY), [sending]);
        let sent = orders(threads(&mut model, ThreadMessage::SentOther(BUSY)));
        assert_eq!(matches!(sent[..], [Command::Steer { .. }]), steers);
    }
}

#[test]
fn what_is_on_its_way_or_waits_is_typed_again_after_a_restart() {
    let mut model = world();
    steers(&mut model, "One");
    types(&mut model, "Two");
    threads(&mut model, ThreadMessage::SentOther(BUSY));
    types(&mut model, "Three");
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let model = Model::new(model.settings, &work, 0, None);
    assert_eq!(draft(&model), "One\n\nTwo\n\nThree");
}

#[test]
fn a_turn_that_failed_is_tried_again_from_its_beginning() {
    let mut model = world();
    let began = model.threads[&BUSY].last_message().unwrap().text;
    let message = steers(&mut model, "The docs too");
    tell(&mut model, [Event::Steered(message)]);
    let failed = Event::TurnEnded(TurnOutcome::Failed("No".into()));
    tell(&mut model, [failed]);
    assert_eq!(model.threads[&BUSY].last_message().unwrap().text, began);
}

#[test]
fn a_question_of_a_turn_that_is_to_stop_takes_no_message_for_its_answer() {
    let mut model = world();
    let message = steers(&mut model, "One");
    let asked = Question {
        request: RequestId(77),
        text: "Which?".into(),
        choices: Vec::new(),
        many: false,
    };
    tell(&mut model, [Event::QuestionAsked(asked)]);
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert!(says(&mut model, "Two").is_empty());
    let next = tell(&mut model, [Event::NotSteered(message), STOPPED]);
    assert_eq!(prompt(&orders(next)), "Two");
    assert_eq!(draft(&model), "One");
}

#[test]
fn what_is_removed_from_the_queue_is_not_kept_either() {
    let mut model = world();
    model.settings.sending = Sending::Queue;
    says(&mut model, "One");
    let number = model.threads[&BUSY].queue[0].id;
    let outcome = threads(&mut model, ThreadMessage::Unqueued(BUSY, number));
    assert!(outcome.effects.contains(&Effect::SaveWork));
}

#[test]
fn the_key_sends_only_from_the_message_box() {
    let mut model = world();
    types(&mut model, "One");
    let mut press = |focused| {
        let field = Field {
            focused,
            ..Field::default()
        };
        update(
            &mut model,
            0,
            Message::Field(FieldMessage::Changed(BUSY, field)),
        );
        let key = Message::Key {
            window: WindowId::MAIN,
            action: Action::SendOther,
            area: Size::new(px(1_000.0), px(800.0)),
        };
        orders(update(&mut model, 0, key))
    };
    assert!(press(false).is_empty(), "the keyboard is in another field");
    press(true);
    assert_eq!(draft(&model), "");
}

/// The app was cut off while "One" and "Two" were on their way, and "Two" was
/// said before too.
#[test]
fn what_the_agent_took_as_the_app_went_is_not_typed_again() {
    let mut model = world();
    model.threads.get_mut(&BUSY).unwrap().session = Some("kept".into());
    steers(&mut model, "One");
    steers(&mut model, "Two");
    types(&mut model, "Three");
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let mut again = Model::new(model.settings.clone(), &work, 0, None);
    assert_eq!(draft(&again), "One\n\nTwo\n\nThree");
    threads(&mut again, ThreadMessage::Shown(BUSY));
    let said = |at, text: &str| Past::Prompt {
        at,
        text: text.to_owned().into(),
    };
    let past = vec![said(-90_000, "Two"), said(2_010, "One")];
    tell(&mut again, [Event::Remembered(Ok(past))]);
    assert_eq!(draft(&again), "Two\n\nThree");
}
