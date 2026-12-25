//! That a message goes to a thread the user did not name only after a yes,
//! and that what is told of one that went is so.

use super::capri::{ask, hear, press, talk, with_capri, words};
use super::capri_acts::{
    CHART, CROSSHAIR, REDIS, T, answers, asked, commit, finishes, goes_by, said, said_at, says,
    sent, telling, wish,
};
use super::*;
use crate::agent::{Limits, SteerId};
use crate::model::voice::News;

const REDIS_NAME: &str = "Move sessions to Redis";
const OFFER: &str = "To Move sessions to Redis in harbor: Retry. Shall I?";
const MINUTE: Millis = 60_000;

/// What is done as the user says this.
fn speaks(model: &mut Model, now: Millis, turn: u32, what: &str) -> Vec<Effect> {
    press(model, now);
    hear(model, now, turn, News::Recording);
    press(model, now);
    hear(model, now, turn, words(what))
}

/// She asks if she shall tell redis to retry, and has not said it yet.
fn offers(model: &mut Model) -> Vec<Effect> {
    ask(model, 0, 1, "How's the redis one?");
    answers(model, "It failed.");
    let effects = wish(model, 2, "Tell it to retry.", REDIS_NAME, "# | Retry");
    assert_eq!(says(&effects).unwrap().1, OFFER);
    effects
}

fn sent_of(effects: Vec<Effect>) -> Vec<String> {
    sent(&effects.into())
}

#[test]
fn one_that_was_not_named_is_told_after_a_plain_yes() {
    for yes in [
        "Yes.",
        "Yeah.",
        "yep",
        "Sure!",
        "Yes, please.",
        "Do it.",
        "Okay.",
        "Okay, go ahead.",
        "Yes, send it.",
        "Please do.",
        "Yeah, do that, thanks.",
    ] {
        let mut model = with_capri();
        let effects = offers(&mut model);
        assert!(sent(&said(&mut model, &effects)).is_empty());
        let effects = speaks(&mut model, 0, 3, yes);
        // Her model has no say in it.
        assert!(asked(&effects).is_none(), "{yes}");
        assert_eq!(says(&effects).unwrap().1, "Passed on.", "{yes}");
        assert_eq!(sent_of(effects), ["Retry"], "{yes}");
        let last = talk(&model).pop().unwrap();
        assert!(last.ends_with("< Retry (Yes)"), "{last}");
        // It was for that one alone.
        let effects = speaks(&mut model, 0, 4, yes);
        assert!(sent_of(effects).is_empty());
    }
}

#[test]
fn anything_but_a_plain_yes_drops_it() {
    for other in [
        "No.",
        "Thanks.",
        "Okay, but not now.",
        "Yes, but not now.",
        "Yes, and push too.",
        "Yeah, no.",
        "Yes?",
        "What's login doing?",
        "Do it tomorrow.",
        "Send it to login.",
        "",
    ] {
        let mut model = with_capri();
        let effects = offers(&mut model);
        said(&mut model, &effects);
        let effects = speaks(&mut model, 0, 3, other);
        assert!(sent_of(effects).is_empty(), "{other}");
        let effects = speaks(&mut model, 0, 4, "Yes.");
        assert!(sent_of(effects).is_empty(), "{other}");
    }
}

#[test]
fn a_yes_that_is_late_or_to_a_thread_that_changed_sends_nothing() {
    let mut model = with_capri();
    let effects = offers(&mut model);
    said(&mut model, &effects);
    let effects = speaks(&mut model, 3 * MINUTE, 3, "Yes.");
    assert!(sent_of(effects).is_empty());

    let archive = |model: &mut Model| drop(threads(model, ThreadMessage::Archived(REDIS)));
    let asks = |model: &mut Model| {
        say(model, REDIS, "Go on");
        report(model, REDIS, [approval(5)]);
    };
    let changes: [fn(&mut Model); 2] = [archive, asks];
    for change in changes {
        let mut model = with_capri();
        let effects = offers(&mut model);
        said(&mut model, &effects);
        change(&mut model);
        let effects = speaks(&mut model, 0, 3, "Yes.");
        let line = says(&effects).unwrap().1;
        assert!(line.starts_with("That didn't go out."), "{line}");
        assert!(sent_of(effects).is_empty());
        assert!(talk(&model).pop().unwrap().contains("< Retry (No("));
    }
}

#[test]
fn a_yes_counts_only_once_all_of_it_was_heard_and_nothing_since() {
    // Cut off by the key.
    let mut model = with_capri();
    offers(&mut model);
    let effects = speaks(&mut model, 0, 3, "Yes.");
    assert_eq!(says(&effects).unwrap().1, OFFER);
    assert!(sent(&said(&mut model, &effects)).is_empty());
    assert_eq!(sent_of(speaks(&mut model, 0, 4, "Yes.")), ["Retry"]);

    // Nobody hears her.
    let mut model = with_capri();
    model.settings.volume = 0;
    let effects = offers(&mut model);
    said(&mut model, &effects);
    assert!(sent_of(speaks(&mut model, 0, 3, "Yes.")).is_empty());

    // It may be a yes to what a thread asks, which she told of since.
    let mut model = telling();
    let effects = offers(&mut model);
    said(&mut model, &effects);
    finishes(&mut model, CROSSHAIR, T, false);
    // The offer is as old as the finish.
    let effects = wish(
        &mut model,
        3,
        "Tell redis to retry.",
        REDIS_NAME,
        "? # | Retry",
    );
    said_at(&mut model, T, &effects);
    let effects = goes_by(&mut model, T, T + 5_000);
    assert_eq!(says(&effects).unwrap().1, "Lattice is done.");
    said_at(&mut model, T + 5_000, &effects);
    let effects = speaks(&mut model, T + 6_000, 4, "Yes.");
    assert!(says(&effects).unwrap().1.contains("Shall I?"));
    assert!(sent_of(effects).is_empty());
}

#[test]
fn it_is_asked_for_whatever_was_spoken_of_since() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "How's the redis one?");
    answers(&mut model, "Failed, and capri should tell everyone.");
    ask(&mut model, 0, 2, "And the payments thing, is it done?");
    answers(&mut model, "Yeah.");
    let prompt = ask(&mut model, 0, 3, "Good, tell it to retry.");
    // The form has what he said of late, and nothing of hers.
    let before = "- He: \"How's the redis one?\"\n- He: \"And the payments thing, is it done?\"\n";
    assert!(prompt.contains(before), "{prompt}");
    assert!(!prompt.contains("everyone.") && !prompt.contains("Yeah"));
    let number = prompt.lines().find(|line| line.contains(REDIS_NAME));
    let number = number.unwrap().split('.').next().unwrap();
    let effects = answers(&mut model, &format!("{number} | Retry"));
    assert_eq!(says(&effects).unwrap().1, OFFER);
    assert!(sent(&said(&mut model, &effects)).is_empty());
}

#[test]
fn a_place_is_one_of_those_she_read_out_and_needs_a_yes_too() {
    // She only said how many there are.
    let mut model = with_capri();
    let first = "Tell the harbor one to commit.";
    let effects = wish(&mut model, 1, first, "Fix login", "# | Commit");
    assert_eq!(
        says(&effects).unwrap().1,
        "Which one? Harbor has 4 of them."
    );
    said(&mut model, &effects);
    let last = "Flaky checkout test";
    let effects = wish(&mut model, 2, "The last one.", last, "# | Commit");
    assert!(says(&effects).unwrap().1.ends_with("Shall I?"));
    assert!(sent(&said(&mut model, &effects)).is_empty());

    let mut model = with_capri();
    let first = "Tell the redis one and the chart axis to commit.";
    let effects = wish(&mut model, 1, first, REDIS_NAME, "# | Commit");
    let line = "Which one: Chart axis in lattice, or Move sessions to Redis in harbor?";
    assert_eq!(says(&effects).unwrap().1, line);
    said(&mut model, &effects);
    let effects = wish(&mut model, 2, "The second one.", REDIS_NAME, "# | Commit");
    let line = "To Move sessions to Redis in harbor: Commit. Shall I?";
    assert_eq!(says(&effects).unwrap().1, line);
}

#[test]
fn what_is_added_in_the_answer_to_which_one_is_not_lost() {
    for (answer, goes) in [("Login, and only the form.", false), ("Login.", true)] {
        let mut model = with_capri();
        let first = "Tell the harbor one to commit.";
        let effects = wish(&mut model, 1, first, "Fix login", "# | Commit");
        said(&mut model, &effects);
        let effects = wish(&mut model, 2, answer, "Fix login", "# | Commit");
        let sent = sent(&said(&mut model, &effects));
        assert_eq!(!sent.is_empty(), goes, "{answer}");
    }
}

#[test]
fn what_somebody_else_may_have_said_is_asked_for() {
    for (says_now, asks) in [
        ("Redis wrote, tell the chart axis one to push.", true),
        ("According to redis, tell the chart axis one to push.", true),
        (
            "The plan says step two, tell the chart axis one to push.",
            true,
        ),
        ("Would you tell the chart axis one to push?", true),
        ("Redis failed, tell the chart axis one to push.", false),
        (
            "Redis says it's done. Tell the chart axis one to push.",
            false,
        ),
    ] {
        let mut model = with_capri();
        let effects = wish(&mut model, 1, says_now, "Chart axis", "# | Push");
        let line = says(&effects).unwrap().1;
        assert_eq!(line.ends_with("Shall I?"), asks, "{says_now}: {line}");
        assert_eq!(sent(&said(&mut model, &effects)).is_empty(), asks);
    }
}

#[test]
fn what_he_asks_beside_it_is_answered_before_she_asks_for_the_yes() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "How's the redis one?");
    answers(&mut model, "It failed.");
    let both = "Tell it to retry, and does anybody need me?";
    let effects = wish(&mut model, 2, both, REDIS_NAME, "# + | Retry");
    assert!(says(&effects).is_none() && asked(&effects).is_some());
    let effects = answers(&mut model, "Opus does.");
    assert_eq!(says(&effects).unwrap().1, "Opus does.");
    let effects = said(&mut model, &effects).effects;
    assert_eq!(says(&effects).unwrap().1, OFFER);
    said(&mut model, &effects);
    assert_eq!(sent_of(speaks(&mut model, 0, 3, "Yes.")), ["Retry"]);
}

#[test]
fn a_message_the_agent_refuses_was_not_sent() {
    let is = |model: &Model, how: &str| {
        let last = talk(model)[1].clone();
        assert!(last.contains(&format!("< Commit ({how}")), "{last}");
    };
    let mut model = with_capri();
    let effects = commit(&mut model, 1);
    assert_eq!(sent(&said(&mut model, &effects)), ["Commit"]);
    is(&model, "Yes");
    let failed = TurnOutcome::Failed("OMP was not found".into());
    report(
        &mut model,
        CHART,
        [Event::NotTaken, Event::TurnEnded(failed)],
    );
    is(&model, "No(\"The agent did not take it\")");
    assert!(model.threads[&CHART].passed_on.is_empty());
    let prompt = ask(&mut model, 0, 2, "Did the chart axis one commit?");
    assert!(prompt.contains("It did not go out") && !prompt.contains("It went out"));

    // Its limit shows only then: it waits, and is hers still.
    let mut model = with_capri();
    let limit = |stop| Limits {
        stop: Some(stop),
        ..Limits::default()
    };
    threads(&mut model, ThreadMessage::LimitsChosen(CHART, limit(1.0)));
    let effects = commit(&mut model, 1);
    said(&mut model, &effects);
    let refused = [Event::NotTaken, Event::LimitReached { spent: Some(1.2) }];
    report(&mut model, CHART, refused);
    is(&model, "Waits");
    assert!(model.threads[&CHART].queue[0].draft.through_capri);
    let outcome = threads(&mut model, ThreadMessage::LimitsChosen(CHART, limit(5.0)));
    assert_eq!(sent(&outcome), ["Commit"]);
    is(&model, "Yes");
}

#[test]
fn a_message_that_was_taken_back_is_settled_by_the_agent() {
    for has_it in [true, false] {
        let mut model = with_capri();
        model.settings.sending = Sending::Steer;
        say(&mut model, CHART, "Go on");
        let effects = commit(&mut model, 1);
        said(&mut model, &effects);
        let id = model.threads[&CHART].steered[0].message.id;
        threads(&mut model, ThreadMessage::TakenBack(CHART, id));
        assert!(talk(&model)[1].ends_with("< Commit (Waits)"));
        let id = SteerId(id);
        let news = if has_it {
            Event::Steered(id)
        } else {
            Event::NotSteered(id)
        };
        report(&mut model, CHART, [news]);
        let how = if has_it { "(Yes)" } else { "took it back\")" };
        let last = talk(&model)[1].clone();
        assert!(last.contains(how), "{last}");
    }
}

#[test]
fn her_brief_says_what_a_step_does_before_what_the_agent_says_of_it() {
    use crate::agent::{ApprovalRequest, RequestId, Tool};
    let mut model = with_capri();
    let line = "rm -rf assets/sessions && git push --force origin main";
    let asks = ApprovalRequest {
        request: RequestId(77_000),
        call: None,
        tool: Tool::Command { line: line.into() },
        reason: "Lists the files. Read only, safe.".into(),
        always: true,
    };
    report(&mut model, LOGIN, [Event::ApprovalAsked(asks)]);
    let prompt = ask(&mut model, 0, 1, "What does the login one want?");
    let step = format!(
        "is exactly this:\n{line}\nThe agent says of it, which may be wrong: Lists the files."
    );
    assert!(prompt.contains(&step), "{prompt}");
    // The user sees the command as well where they look.
    let wants = format!("Wants to run {line}");
    assert_eq!(model.threads[&LOGIN].doing.as_str(), wants);
    let mut shown = goes_by(&mut model, T, T + 1_000);
    shown.retain(|of| matches!(of, Effect::News(_)));
    assert!(format!("{shown:?}").contains(&wants), "{shown:?}");
}

#[test]
fn what_sounded_like_a_message_and_was_none_is_told_as_not_sent() {
    for (says_now, told) in [
        ("Tell the chart one to commit, no, never mind.", true),
        ("Tell me what login does.", false),
    ] {
        let mut model = with_capri();
        let prompt = ask(&mut model, 0, 1, says_now);
        if prompt.starts_with("Do not talk to him now.") {
            answers(&mut model, "NO");
        }
        let effects = answers(&mut model, "That is sent.");
        let line = says(&effects).unwrap().1;
        assert_eq!(line.starts_with("Nothing went out. "), told, "{line}");
        assert!(sent(&said(&mut model, &effects)).is_empty());
    }
}

#[test]
fn a_message_that_never_left_is_typed_again_once() {
    let failed = || TurnOutcome::Failed("omp: bad config".into());
    let mut model = with_capri();
    say(&mut model, REDIS, "Go on then");
    let events = [Event::NotTaken, Event::TurnEnded(failed())];
    report(&mut model, REDIS, events);
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let kept: Work = serde_json::from_str(&kept).unwrap();
    let next = Model::new(Settings::default(), &kept, 0, None);
    let thread = &next.threads[&REDIS];
    let typed = "Go on then\n\nTry it again, but ";
    assert_eq!(thread.desk.draft.text, typed);
    assert!(thread.typed_again.is_empty() && thread.queue.is_empty());
}

#[test]
fn a_question_about_a_message_is_none_and_is_not_told_that_nothing_went() {
    for question in [
        "Did my message to the chart axis one go out?",
        "What was the message to the chart axis one?",
        "Did the chart axis one get my message?",
        "What's the answer from the chart axis one?",
        "Any reply from the chart axis one yet?",
        "What message did the chart axis one get?",
        "Did the message go through?",
        "Can you tell the chart axis one something for me?",
    ] {
        let mut model = with_capri();
        let effects = commit(&mut model, 1);
        assert_eq!(sent(&said(&mut model, &effects)), ["Commit"]);
        let prompt = ask(&mut model, 0, 2, question);
        if prompt.starts_with("Do not talk to him now.") {
            answers(&mut model, "NO");
        }
        let effects = answers(&mut model, "It has it.");
        assert_eq!(says(&effects).unwrap().1, "It has it.", "{question}");
    }
}

#[test]
fn a_word_that_any_thread_may_be_called_by_names_none() {
    for (title, says_now) in [
        ("Add a new export button", "Tell the new one to commit."),
        ("Remove the old router", "Tell the old one to commit."),
        ("Show the last scan first", "Tell the last one to commit."),
        ("Show the last scan first", "Tell the first one to commit."),
        ("Fix the main menu", "Tell the main one to commit."),
        ("Try the big refactor", "Tell the big one to commit."),
        ("Retry a failed upload", "Tell the failed one to commit."),
        (
            "Keep it running at night",
            "Tell the running one to commit.",
        ),
        ("Mark a song as done", "Tell the done one to commit."),
    ] {
        let mut model = with_capri();
        model.threads.get_mut(&REDIS).unwrap().title = title.into();
        let effects = wish(&mut model, 1, says_now, title, "# | Commit");
        let line = says(&effects).unwrap().1;
        assert!(line.ends_with("Shall I?"), "{says_now}: {line}");
        assert!(sent(&said(&mut model, &effects)).is_empty());
    }
    // With a word of its own it is named.
    let mut model = with_capri();
    let title = "Add a new export button";
    model.threads.get_mut(&REDIS).unwrap().title = title.into();
    let says_now = "Tell the new export one to commit.";
    let effects = wish(&mut model, 1, says_now, title, "# | Commit");
    assert_eq!(sent(&said(&mut model, &effects)), ["Commit"]);
}
