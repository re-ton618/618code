use super::*;
use crate::agent::{Command, Event, TurnOutcome};
use crate::model::field::Message as FieldMessage;
use crate::model::settings::Sending;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, commands, update};

/// It works, so what is sent to it waits; and one that rests.
const BUSY: ThreadId = ThreadId(1);
const RESTING: ThreadId = ThreadId(8);

fn lines(what: &str, count: usize) -> String {
    (1..=count).map(|at| format!("{what} {at}\n")).collect()
}

/// What is to be written is, as in a field that is not on screen.
fn field(model: &mut Model, message: FieldMessage) {
    for effect in update(model, 0, Message::Field(message)).effects {
        if let Effect::Write(thread, written) = effect {
            field(model, FieldMessage::Unseen(thread, written));
        }
    }
}

fn paste(model: &mut Model, thread: ThreadId, text: &str) {
    field(model, FieldMessage::Pasted(thread, text.to_owned()));
}

fn threads(model: &mut Model, message: ThreadMessage) -> Vec<Effect> {
    update(model, 0, Message::Threads(message)).effects
}

fn typed(model: &mut Model, thread: ThreadId, text: &str) {
    threads(model, ThreadMessage::DraftChanged(thread, text.to_owned()));
}

fn draft(model: &Model, thread: ThreadId) -> &Draft {
    &model.desk(thread).unwrap().draft
}

/// What sending tells the agent.
fn told(model: &mut Model, thread: ThreadId) -> String {
    let effects = threads(model, ThreadMessage::Sent(thread));
    let prompt = effects.iter().find_map(|effect| match effect {
        Effect::Order(order) => match &order.command {
            Command::Prompt { text, .. } => Some(text.to_string()),
            _ => None,
        },
        _ => None,
    });
    prompt.expect("it goes out")
}

#[test]
fn long_pastes_are_folded_and_go_out_whole_where_they_were() {
    let mut model = crate::testing::world();
    let (first, second) = (lines("log", 84), "x".repeat(20_000));
    typed(&mut model, RESTING, "Why this: ");
    paste(&mut model, RESTING, &first.replace('\n', "\r\n"));
    paste(&mut model, RESTING, " and this ");
    paste(&mut model, RESTING, &second);
    let of = draft(&model, RESTING);
    assert_eq!(of.text, "Why this: \u{24f5} and this \u{24f6}");
    assert_eq!(
        of.in_short(),
        "Why this: [Pasted, 84 lines] and this [Pasted, 20k characters]"
    );
    assert_eq!(
        told(&mut model, RESTING),
        format!("Why this: {first} and this {second}")
    );
    assert!(draft(&model, RESTING).is_empty());
}

#[test]
fn a_short_paste_stays_as_it_is() {
    let mut model = crate::testing::world();
    let short = lines("a", 10);
    paste(&mut model, RESTING, &short);
    assert_eq!(draft(&model, RESTING).text, short);
}

#[test]
fn a_paste_comes_back_with_its_mark_after_undo() {
    let mut model = crate::testing::world();
    let (first, second) = (lines("a", 20), lines("b", 20));
    paste(&mut model, RESTING, &first);
    typed(&mut model, RESTING, "");
    paste(&mut model, RESTING, &second);
    // Another does not take the mark, which would bring back the wrong one.
    assert_eq!(draft(&model, RESTING).text, "\u{24f6}");
    typed(&mut model, RESTING, "\u{24f5}");
    assert_eq!(draft(&model, RESTING).whole(), first);
}

#[test]
fn a_paste_opens_in_its_place_or_goes() {
    let mut model = crate::testing::world();
    let (first, second) = (lines("a", 20), lines("b", 20));
    typed(&mut model, RESTING, "\u{1f600} ");
    paste(&mut model, RESTING, &first);
    paste(&mut model, RESTING, &second);
    field(&mut model, FieldMessage::Opened(RESTING, '\u{24f5}'));
    let of = draft(&model, RESTING);
    assert_eq!(of.text, format!("\u{1f600} {first}\u{24f6}"));
    assert_eq!(of.folded().len(), 1);
    field(&mut model, FieldMessage::Removed(RESTING, '\u{24f6}'));
    assert_eq!(draft(&model, RESTING).whole(), format!("\u{1f600} {first}"));
}

#[test]
fn what_waited_comes_back_with_the_pastes_of_each_message() {
    let mut model = crate::testing::world();
    model.settings.sending = Sending::Queue;
    let texts = ["a", "b", "c"].map(|of| lines(of, 20));
    for (at, text) in texts.iter().enumerate() {
        typed(&mut model, BUSY, &format!("{at}: "));
        paste(&mut model, BUSY, text);
        if at < 2 {
            threads(&mut model, ThreadMessage::Sent(BUSY));
        }
    }
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    let of = draft(&model, BUSY);
    assert_eq!(of.text, "0: \u{24f5}\n\n1: \u{24f6}\n\n2: \u{24f7}");
    let [a, b, c] = &texts;
    assert_eq!(of.whole(), format!("0: {a}\n\n1: {b}\n\n2: {c}"));

    // Nothing waits: a paste that undo took out may still come back.
    let mut model = crate::testing::world();
    paste(&mut model, BUSY, a);
    typed(&mut model, BUSY, "");
    let ended = Event::TurnEnded(TurnOutcome::Failed("No".into()));
    let report = crate::agent::Report {
        thread: BUSY,
        at: 0,
        event: ended,
    };
    update(&mut model, 0, Message::Agents(vec![report]));
    typed(&mut model, BUSY, "\u{24f5}");
    assert_eq!(draft(&model, BUSY).whole(), *a);
}

#[test]
fn a_draft_is_kept_with_what_is_folded_in_it() {
    let mut model = crate::testing::world();
    let (gone, kept) = (lines("a", 20), lines("b", 20));
    paste(&mut model, RESTING, &gone);
    typed(&mut model, RESTING, "");
    paste(&mut model, RESTING, &kept);
    let saved = serde_json::to_string(&model.work(0)).unwrap();
    assert!(!saved.contains("a 1"));
    let work: crate::model::saved::Work = serde_json::from_str(&saved).unwrap();
    let again = Model::new(crate::model::settings::Settings::default(), &work, 0, None);
    assert_eq!(draft(&again, RESTING).whole(), kept);
}

#[test]
fn a_command_that_is_pasted_is_one() {
    let mut model = crate::testing::world();
    let text = format!("\n/move {}", lines("a", 20));
    paste(&mut model, RESTING, &text);
    assert!(commands::refused(&model, RESTING).is_some());
    assert!(!model.can_send(RESTING));
    let text = text.replace("move", "compact");
    typed(&mut model, RESTING, "");
    paste(&mut model, RESTING, &text);
    assert_eq!(told(&mut model, RESTING), text.trim_start());
}

#[test]
fn a_long_message_shows_how_it_begins_and_ends() {
    assert_eq!(shortened(&lines("a", 16)), None);
    let said = format!("Look:\n{}What is it?\n", lines("a", 84));
    let short = shortened(&said).unwrap();
    assert_eq!(short.begins.as_str(), "Look:\na 1\na 2\na 3");
    assert_eq!(short.more.as_str(), "78 more lines");
    assert_eq!(short.ends.as_str(), "a 82\na 83\na 84\nWhat is it?");
    assert_eq!(format!("{}\n{}\n", short.begins, short.rest), said);

    let said = format!("{}\u{e4}", "x".repeat(20_000));
    let short = shortened(&said).unwrap();
    assert_eq!(short.more.as_str(), "19201 more characters");
    assert!(short.is_cut && short.begins.ends_with('x'));
    assert_eq!(format!("{}{}", short.begins, short.rest), said);
    assert!(short.ends_cut && short.ends.starts_with('x'));
    assert!(short.ends.ends_with('\u{e4}'));
}

/// Numbers in circles are the user's own, wherever they come from.
const OWN: &str = "see \u{2460} above, then \u{2461}";

#[test]
fn a_letter_of_the_users_is_never_a_paste() {
    let log = lines("log", 20);
    let own = format!("{OWN}\n{}", lines("a", 20));

    // In a paste that is opened.
    let mut model = crate::testing::world();
    paste(&mut model, RESTING, &own);
    let mark = draft(&model, RESTING).folded()[0].mark;
    field(&mut model, FieldMessage::Opened(RESTING, mark));
    assert_eq!(told(&mut model, RESTING), own);

    // In a short one after a long one, there or taken out.
    for removed in [false, true] {
        let mut model = crate::testing::world();
        paste(&mut model, RESTING, &log);
        if removed {
            let mark = draft(&model, RESTING).folded()[0].mark;
            field(&mut model, FieldMessage::Removed(RESTING, mark));
        }
        paste(&mut model, RESTING, OWN);
        let before = if removed { "" } else { &log };
        assert_eq!(told(&mut model, RESTING), format!("{before}{OWN}"));
    }

    // Typed, as a paste that waited comes back.
    let mut model = crate::testing::world();
    model.settings.sending = Sending::Queue;
    paste(&mut model, BUSY, &log);
    threads(&mut model, ThreadMessage::Sent(BUSY));
    typed(&mut model, BUSY, OWN);
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    assert_eq!(draft(&model, BUSY).whole(), format!("{log}\n\n{OWN}"));
}

#[test]
fn what_is_told_to_a_new_thread_is_unfolded_once() {
    let mut model = crate::testing::world();
    let own = format!("{OWN} \u{24f5}\n{}", lines("a", 20));
    let tab = crate::model::tabs::Kind::Thread(RESTING);
    model.show(crate::model::WindowId::MAIN, tab);
    typed(&mut model, RESTING, "/new ");
    paste(&mut model, RESTING, &own);
    let text = format!("/new {}", draft(&model, RESTING).folded()[0].mark);
    typed(&mut model, RESTING, &text);
    assert_eq!(told(&mut model, RESTING), own.trim_end());
}

#[test]
fn a_paste_on_its_way_to_the_field_outlives_what_is_sent_or_given_back() {
    let log = lines("log", 20);
    let paste_of = |model: &mut Model| {
        let pasted = FieldMessage::Pasted(BUSY, log.clone());
        let effects = update(model, 0, Message::Field(pasted)).effects;
        let [Effect::Write(_, written)] = &effects[..] else {
            panic!("{effects:?}");
        };
        written.text.clone()
    };
    for sent in ["Go", "/effort high"] {
        let mut model = crate::testing::world();
        typed(&mut model, BUSY, sent);
        let mark = paste_of(&mut model);
        threads(&mut model, ThreadMessage::Sent(BUSY));
        typed(&mut model, BUSY, &mark);
        assert_eq!(draft(&model, BUSY).whole(), log, "{sent}");
    }

    let mut model = crate::testing::world();
    paste(&mut model, BUSY, &lines("a", 20));
    threads(&mut model, ThreadMessage::Sent(BUSY));
    let mark = paste_of(&mut model);
    threads(&mut model, ThreadMessage::Stopped(BUSY));
    typed(&mut model, BUSY, &mark);
    assert_eq!(draft(&model, BUSY).whole(), log);
}

#[test]
fn what_is_cut_from_the_box_goes_back_with_its_pastes() {
    let mut model = crate::testing::world();
    let log = lines("log", 20);
    paste(&mut model, RESTING, &log);
    let mark = draft(&model, RESTING).text.clone();
    // Long enough to be folded itself.
    let cut = format!("{}{mark}", lines("typed", 20));
    typed(&mut model, RESTING, "");
    paste(&mut model, RESTING, &cut);
    assert_eq!(
        draft(&model, RESTING).whole(),
        format!("{}{log}", lines("typed", 20))
    );
}

#[test]
fn a_mark_is_free_again_once_all_were_used() {
    let mut model = crate::testing::world();
    for at in 0..60 {
        typed(&mut model, RESTING, "");
        paste(&mut model, RESTING, &lines(&format!("log {at}"), 20));
        assert_eq!(draft(&model, RESTING).folded().len(), 1, "{at}");
    }
}
