//! Where Capri is not to pass a message on, or not to that thread: what the
//! user said was not clear, was no wish, or they could not hear it.

use super::capri::{ask, talk, told, with_capri};
use super::capri_acts::{CHART, REDIS, answers, commit, said, says, sent, wish};
use super::*;
use crate::agent::Limits;

const LOGIN_NAME: &str = "Fix login";
const CHART_NAME: &str = "Chart axis";
const REDIS_NAME: &str = "Move sessions to Redis";

/// Whether she asks back, and nothing goes out, where what the user `says` is
/// taken for `form`: each name in braces stands for the thread's number.
fn asks_back(model: &mut Model, turn: u32, says_now: &str, form: &str) -> bool {
    let prompt = ask(model, 0, turn, says_now);
    let mut form = form.to_owned();
    for name in [LOGIN_NAME, CHART_NAME, REDIS_NAME] {
        let line = prompt
            .lines()
            .find(|line| line.contains(&format!("\"{name}\" in ")));
        let number = line.and_then(|line| line.split('.').next()).unwrap_or("?");
        form = form.replace(&format!("{{{name}}}"), number);
    }
    let effects = answers(model, &form);
    let (_, line) = says(&effects).expect("she says something");
    let quiet = sent(&said(model, &effects)).is_empty();
    quiet && line.contains('?') && !line.starts_with("Telling")
}

#[test]
fn in_doubt_nothing_is_sent_and_she_asks() {
    for (before, says_now, form) in [
        // There is no such thread, and the one before is not it.
        (
            Some("How's the chart axis?"),
            "Tell the payments one that we need it today.",
            "? | We need it today",
        ),
        (
            Some("How's the chart axis?"),
            "Tell the payments one that we need it today.",
            "{Chart axis} | We need it today",
        ),
        // The one that is named is the one that is left out.
        (
            None,
            "Tell everyone except Fix login to commit.",
            "? {Chart axis} {Move sessions to Redis} | Commit",
        ),
        (
            None,
            "Tell everyone except Fix login to commit.",
            "{Fix login} | Commit",
        ),
        (
            None,
            "Tell all of them but Fix login to commit.",
            "{Fix login} | Commit",
        ),
        // Two of them.
        (
            None,
            "Tell the redis one and the chart axis to commit.",
            "{Chart axis} | Commit",
        ),
        (
            None,
            "Tell the redis one or the chart axis to commit.",
            "? {Chart axis} {Move sessions to Redis} | Commit",
        ),
        (
            None,
            "Tell the chart axis to commit.",
            "? {Chart axis} {Move sessions to Redis} | Commit",
        ),
        (
            None,
            "Tell the chart axis to commit.",
            "{Move sessions to Redis} | Commit",
        ),
    ] {
        let mut model = with_capri();
        let mut turn = 1;
        if let Some(before) = before {
            ask(&mut model, 0, turn, before);
            answers(&mut model, "Done.");
            turn += 1;
        }
        assert!(
            asks_back(&mut model, turn, says_now, form),
            "{says_now} {form}"
        );
    }
}

#[test]
fn what_nobody_can_hear_is_not_sent() {
    let mut model = with_capri();
    model.settings.volume = 0;
    let effects = commit(&mut model, 1);
    assert!(sent(&said(&mut model, &effects)).is_empty());
    assert!(talk(&model)[1].contains("< Commit (No("));
    assert!(model.capri.trouble.is_some());
}

#[test]
fn it_is_no_thread_once_a_question_only_brushed_another() {
    let of = |questions: &[&str]| {
        let mut model = with_capri();
        for (turn, question) in (1..).zip(questions) {
            ask(&mut model, 0, turn, question);
            answers(&mut model, "Yeah.");
        }
        let turn = questions.len() as u32 + 1;
        let prompt = ask(&mut model, 0, turn, "Nice, tell it to commit.");
        let is_it = |line: &&str| line.starts_with("You two spoke of thread ");
        let it = prompt.lines().find(is_it)?;
        let number = it.split(' ').nth(5)?.to_owned();
        let line = prompt
            .lines()
            .find(|line| line.starts_with(&format!("{number}. ")));
        Some(line?.split('"').nth(1)?.to_owned())
    };
    let redis = "How's the redis one?";
    assert_eq!(of(&[redis]).as_deref(), Some(REDIS_NAME));
    assert_eq!(
        of(&[redis, "What is the chart axis one doing?"]).as_deref(),
        Some(CHART_NAME)
    );
    assert_eq!(of(&[redis, "Is it done?"]).as_deref(), Some(REDIS_NAME));
    // "Flaky checkout test", "Release notes for 2.4", "Rate limit the …".
    for brushes in [
        "Did the test pass?",
        "And how long did the release take?",
        "Did the rate go up?",
    ] {
        assert_eq!(of(&[redis, brushes]), None, "{brushes}");
    }
}

#[test]
fn a_thread_that_is_gone_is_not_it() {
    let mut model = with_capri();
    let project = model.threads[&REDIS].desk.project;
    ask(&mut model, 0, 1, "How's the redis one?");
    answers(&mut model, "Fine.");
    wish(&mut model, 2, "Tell the redis one.", REDIS_NAME, "# |");
    let remove = |model: &mut Model| {
        let all = model.threads.values();
        let all: Vec<_> = all
            .filter(|of| of.desk.project == project)
            .map(|of| of.id)
            .collect();
        for id in all {
            threads(model, ThreadMessage::Stopped(id));
            threads(model, ThreadMessage::Archived(id));
        }
        update(
            model,
            0,
            Message::Projects(ProjectMessage::Removed(project)),
        );
        assert!(!model.threads.contains_key(&REDIS));
    };
    remove(&mut model);
    // Neither as the one she asked about, nor as "it".
    ask(&mut model, 0, 3, "Tell it to commit.");
    let effects = answers(&mut model, "? | Commit");
    assert_eq!(says(&effects).unwrap().1, "Which thread do you mean?");

    // It goes as she says what she is about to send.
    let mut model = with_capri();
    let effects = wish(
        &mut model,
        1,
        "Tell the redis one to retry.",
        REDIS_NAME,
        "# | Retry",
    );
    remove(&mut model);
    assert!(sent(&said(&mut model, &effects)).is_empty());
    assert!(talk(&model)[1].contains("< Retry (No("));
}

#[test]
fn a_message_that_came_back_is_not_told_as_sent() {
    let queued = || {
        let mut model = with_capri();
        model.settings.sending = Sending::Queue;
        say(&mut model, CHART, "Go on");
        let effects = commit(&mut model, 1);
        said(&mut model, &effects);
        model
    };
    let mut model = queued();
    let is = |model: &Model, how: &str| talk(model)[1].ends_with(&format!("< Commit ({how})"));
    assert!(is(&model, "Waits"), "{:?}", talk(&model));
    report(&mut model, CHART, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert!(is(&model, "Yes"));

    let mut model = queued();
    let failed = Event::TurnEnded(TurnOutcome::Failed("Overloaded".into()));
    let outcome = report(&mut model, CHART, [failed]);
    assert_eq!(model.threads[&CHART].desk.draft.text, "Commit");
    assert!(
        talk(&model)[1].contains("message box"),
        "{:?}",
        talk(&model)
    );
    assert!(outcome.effects.contains(&Effect::SaveTalk));
    let prompt = ask(&mut model, 0, 2, "Did the chart one commit?");
    assert!(prompt.contains("It did not go out") && !prompt.contains("It went out"));

    // Taken off by hand.
    let mut model = queued();
    let number = model.threads[&CHART].queue[0].id;
    threads(&mut model, ThreadMessage::Unqueued(CHART, number));
    assert!(
        talk(&model)[1].contains("took it back"),
        "{:?}",
        talk(&model)
    );
}

#[test]
fn at_its_limit_a_thread_has_the_message_wait_and_she_says_so() {
    let mut model = with_capri();
    let limits = Limits {
        stop: Some(1.0),
        ..Limits::default()
    };
    threads(&mut model, ThreadMessage::LimitsChosen(CHART, limits));
    say(&mut model, CHART, "Go on");
    report(
        &mut model,
        CHART,
        [
            Event::LimitReached { spent: Some(1.2) },
            Event::TurnEnded(TurnOutcome::Finished),
        ],
    );
    let effects = commit(&mut model, 1);
    let (_, line) = says(&effects).unwrap();
    assert!(line.contains("spending limit"), "{line}");
    assert!(sent(&said(&mut model, &effects)).is_empty());
    assert_eq!(model.threads[&CHART].queue.len(), 1);
    assert!(talk(&model)[1].ends_with("< Commit (Waits)"));
}

#[test]
fn a_wish_cut_off_while_she_thinks_is_told_as_not_sent() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "Tell the chart one to commit.");
    let title = REDIS_NAME;
    let effects = wish(
        &mut model,
        2,
        "Tell the redis one to retry.",
        title,
        "# | Retry",
    );
    let (_, line) = says(&effects).unwrap();
    assert!(line.contains("The one before didn't go out"), "{line}");
    assert!(talk(&model)[1].starts_with("! "), "{:?}", talk(&model));
    said(&mut model, &effects);
    ask(&mut model, 0, 3, "Tell the chart one to commit.");
    let prompt = ask(&mut model, 0, 4, "How's it going?");
    assert!(prompt.contains("Nothing went to a thread"), "{prompt}");
    let effects = answers(&mut model, "All quiet.");
    let line = "The one before didn't go out, you cut me off. All quiet.";
    assert_eq!(says(&effects).unwrap().1, line);
    // Once, and a question that is cut off is no message.
    ask(&mut model, 0, 5, "What's up?");
    ask(&mut model, 0, 6, "How's redis?");
    let effects = answers(&mut model, "It failed.");
    assert_eq!(says(&effects).unwrap().1, "It failed.");
}

#[test]
fn an_answer_to_which_one_may_name_another() {
    let mut model = with_capri();
    let says_now = "Tell the chart axis one to commit. Actually no, tell redis to.";
    let form = "{Move sessions to Redis} | Commit";
    assert!(asks_back(&mut model, 1, says_now, form));
    let effects = wish(&mut model, 2, "The redis one.", REDIS_NAME, "# | Commit");
    assert_eq!(sent(&said(&mut model, &effects)), ["Commit"]);

    // Or be a wish of its own.
    let mut model = with_capri();
    wish(
        &mut model,
        1,
        "Tell the harbor one to push.",
        LOGIN_NAME,
        "# | Push",
    );
    let effects = commit(&mut model, 2);
    assert!(says(&effects).unwrap().1.starts_with("Telling Chart axis"));
}

#[test]
fn all_of_a_message_is_read_out() {
    let mut model = with_capri();
    let long = "word ".repeat(60);
    let says_now = format!("Tell the chart one to {long}and then stop.");
    let form = format!("# | {long}and then stop");
    let effects = wish(&mut model, 1, &says_now, CHART_NAME, &form);
    let (_, line) = says(&effects).unwrap();
    assert!(line.ends_with("word and then stop."), "{line}");
    assert_eq!(line.matches("ord").count(), 60);
}

#[test]
fn no_line_of_a_message_is_lost_and_a_question_beside_a_refusal_is_answered() {
    let mut model = with_capri();
    let says_now = "Tell the chart one to run the tests but leave the colors alone.";
    let form = "# | Run the tests\nbut leave the colors alone";
    let effects = wish(&mut model, 1, says_now, CHART_NAME, form);
    let sent = sent(&said(&mut model, &effects));
    assert_eq!(sent, ["Run the tests but leave the colors alone"]);

    let mut model = with_capri();
    let both = "Tell the gapless one to go on, and what's redis doing?";
    let title = "Gapless playback of Opus";
    let effects = wish(&mut model, 1, both, title, "# + | Go on");
    assert!(says(&effects).unwrap().1.contains("allow something"));
    assert!(told(&effects).iter().any(|of| of.starts_with("ask ")));
}
