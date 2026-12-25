//! Capri: what comes of each press of her key, of the races between it, the
//! microphone, her model and her voice, and what she is told.

use super::*;
use crate::model::aside::Message as AsideMessage;
use crate::model::capri::talk::{GOES_ON, KEPT, SavedTalk, Talk, Words};
use crate::model::capri::{
    Cue, GIVES_UP, MOST, Message as CapriMessage, Order, PATIENCE, Phase, phase,
};
use crate::model::settings::Message as SettingsMessage;
use crate::model::voice::engines::{self, Ready};
use crate::model::voice::{self, Message as VoiceMessage, News, Stage};

pub(super) const HOUR: Millis = 60 * 60_000;

/// The world with her in it.
pub(super) fn with_capri() -> Model {
    let mut model = model();
    model.settings.capri.on = true;
    model
}

/// What is to be done with the microphone, and for her, in a line each.
pub(super) fn told(effects: &[Effect]) -> Vec<String> {
    let told = effects.iter().filter_map(|effect| match effect {
        Effect::Voice(voice::Order::Start(capture, _)) => Some(format!("start {capture}")),
        Effect::Voice(order) => Some(format!("{order:?}").to_lowercase()),
        Effect::Capri(Order::Ask(question)) => Some(format!("ask {}", question.number)),
        Effect::Capri(Order::Say(number, what)) => Some(format!("say {number} {what}")),
        Effect::Capri(Order::Hush) => Some("hush".to_owned()),
        Effect::Capri(Order::Quiet) => Some("quiet".to_owned()),
        Effect::Capri(Order::Cue(Cue::Listens)) => Some("up".to_owned()),
        Effect::Capri(Order::Cue(Cue::Heard)) => Some("down".to_owned()),
        _ => None,
    });
    told.collect()
}

pub(super) fn capri(model: &mut Model, now: Millis, message: CapriMessage) -> Vec<String> {
    told(&update(model, now, Message::Capri(message)).effects)
}

pub(super) fn press(model: &mut Model, now: Millis) -> Vec<String> {
    capri(model, now, CapriMessage::Pressed)
}

pub(super) fn answer(model: &mut Model, now: Millis, number: u32, said: &str) -> Vec<String> {
    let said = Ok(said.to_owned());
    capri(model, now, CapriMessage::Answered(number, said))
}

pub(super) fn spoken(model: &mut Model, number: u32) -> Vec<String> {
    capri(model, 0, CapriMessage::Spoken(number, Ok(())))
}

pub(super) fn hear(model: &mut Model, now: Millis, capture: u32, news: News) -> Vec<Effect> {
    let heard = VoiceMessage::Heard(vec![(capture, news)]);
    update(model, now, Message::Voice(heard)).effects
}

pub(super) fn tick(model: &mut Model, now: Millis) -> Vec<String> {
    told(&update(model, now, Message::Voice(VoiceMessage::Ticked)).effects)
}

pub(super) fn words(words: &str) -> News {
    News::Ended {
        words: words.to_owned(),
        error: None,
    }
}

/// Says `what` to her as this capture; the prompt of what her model is
/// asked.
pub(super) fn ask(model: &mut Model, now: Millis, capture: u32, what: &str) -> String {
    press(model, now);
    hear(model, now, capture, News::Recording);
    press(model, now);
    let asked = hear(model, now, capture, words(what));
    let prompt = asked.into_iter().find_map(|effect| match effect {
        Effect::Capri(Order::Ask(question)) => Some(question.prompt),
        _ => None,
    });
    prompt.expect("her model is asked")
}

/// All that was said, in a line each.
pub(super) fn talk(model: &Model) -> Vec<String> {
    let talk = &model.capri.talk;
    let rows = talk.numbers().map(|number| talk.row(number).unwrap());
    let line = |words: Words| match words {
        Words::Asked(words) => format!("> {words}"),
        Words::Said(words) | Words::Checks(words) => words.to_string(),
        Words::Failed(why) | Words::Dropped(why) => format!("! {why}"),
        Words::Told { to, words, went } => format!("{to} < {words} ({went:?})"),
    };
    rows.map(|row| line(row.entry.words)).collect()
}

/// A world that starts at `epoch` with what `model` keeps, whose own did at
/// `began`, through what is written.
pub(super) fn next_run(model: &Model, began: Millis, epoch: Millis) -> Model {
    let written = serde_json::to_string(&model.capri.talk.saved(began)).unwrap();
    let kept: SavedTalk = serde_json::from_str(&written).unwrap();
    let mut next = with_capri();
    next.capri.talk = Talk::restored(kept, epoch);
    next
}

#[test]
fn a_press_listens_the_next_one_asks_and_the_answer_is_spoken() {
    let mut model = with_capri();
    assert_eq!(press(&mut model, 0), ["start 1"]);
    assert_eq!(phase(&model), Some(Phase::Opening));
    assert_eq!(told(&hear(&mut model, 900, 1, News::Recording)), ["up"]);
    assert_eq!(phase(&model), Some(Phase::Listening));
    assert_eq!(press(&mut model, 3_000), ["stop(1)", "down"]);
    // A press too many while it is written down changes nothing.
    assert_eq!(press(&mut model, 3_100), [""; 0]);
    let asked = hear(&mut model, 3_500, 1, words(" What's up? "));
    assert_eq!(told(&asked), ["ask 1"]);
    let Some(Effect::Capri(Order::Ask(question))) = asked.first() else {
        panic!("{asked:?}");
    };
    assert!(question.prompt.ends_with("\nHe says now: What's up?"));
    assert_eq!(question.model.as_str(), "anthropic/opus");
    assert_eq!(question.effort, crate::agent::Effort::Off);
    assert_eq!(phase(&model), Some(Phase::Thinking));

    let said = "**All quiet** \u{2014} go kill\nyour `boss`.";
    let says = answer(&mut model, 4_000, 1, said);
    assert_eq!(says, ["say 2 All quiet, go kill your boss."]);
    assert_eq!(phase(&model), Some(Phase::Speaking));
    spoken(&mut model, 2);
    assert_eq!(phase(&model), None);
    assert_eq!(
        talk(&model),
        ["> What's up?", "All quiet, go kill your boss."]
    );
    // None of it is in a thread's draft.
    assert!(
        model
            .threads
            .values()
            .all(|of| !of.desk.draft.text.contains("up?"))
    );
}

#[test]
fn a_press_cuts_her_off_and_what_is_late_is_passed_over() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "What's up?");
    assert_eq!(press(&mut model, 100), ["hush", "start 2"]);
    assert_eq!(answer(&mut model, 200, 1, "Too late."), [""; 0]);
    // Before the microphone was open there was nothing to hear.
    let says = press(&mut model, 300);
    assert_eq!(says[0], "drop(2)");
    assert!(says[1].starts_with("say 2 Hang on"), "{says:?}");
    assert_eq!(press(&mut model, 400), ["hush", "start 3"]);
    assert_eq!(spoken(&mut model, 2), [""; 0]);
    assert_eq!(phase(&model), Some(Phase::Opening));
    hear(&mut model, 500, 3, News::Recording);
    press(&mut model, 600);
    let says = told(&hear(&mut model, 700, 3, words("  ")));
    assert_eq!(says, ["say 3 Didn't catch that."]);
    assert_eq!(capri(&mut model, 800, CapriMessage::Hushed), ["hush"]);
    assert_eq!(phase(&model), None);
}

#[test]
fn what_goes_wrong_is_spoken_and_kept_to_read() {
    let mut model = with_capri();
    let trouble = |model: &Model| model.capri.trouble.clone().unwrap_or_default();
    press(&mut model, 0);
    let broke = News::Ended {
        words: String::new(),
        error: Some("No microphone".to_owned()),
    };
    let says = told(&hear(&mut model, 0, 1, broke));
    assert!(says[0].starts_with("say 1 Something's off"), "{says:?}");
    assert_eq!(trouble(&model).as_str(), "No microphone");

    ask(&mut model, 0, 2, "What's up?");
    assert_eq!(trouble(&model).as_str(), "");
    let failed = CapriMessage::Answered(2, Err("Overloaded".into()));
    let failed = update(&mut model, 0, Message::Capri(failed)).effects;
    assert!(failed.contains(&Effect::SaveTalk));
    assert!(told(&failed)[0].starts_with("say 3 I can't"));
    assert_eq!(talk(&model), ["> What's up?", "! Overloaded"]);
    let mute = CapriMessage::Spoken(3, Err("No speaker".into()));
    capri(&mut model, 0, mute);
    assert_eq!(trouble(&model).as_str(), "No speaker");
    assert_eq!(phase(&model), None);

    // To silence her loses nothing of it.
    ask(&mut model, 0, 3, "And now?");
    capri(
        &mut model,
        0,
        CapriMessage::Answered(4, Err("Overloaded".into())),
    );
    assert_eq!(capri(&mut model, 0, CapriMessage::Hushed), ["hush"]);
    assert_eq!(talk(&model)[2..], ["> And now?", "! Overloaded"]);

    // Nor is an answer lost with the word before it.
    ask(&mut model, 0, 4, "Still there?");
    tick(&mut model, PATIENCE);
    answer(&mut model, PATIENCE, 6, "Always.");
    let mute = CapriMessage::Spoken(7, Err("No speaker".into()));
    assert_eq!(capri(&mut model, PATIENCE, mute), ["say 8 Always."]);
    spoken(&mut model, 8);

    // Without an engine she says what is missing, and opens nothing.
    engines::stand_in(&mut model, Ready::Missing(60));
    let says = press(&mut model, 0);
    assert!(
        says[0].starts_with("say 9 I can't hear you yet"),
        "{says:?}"
    );
    assert_eq!(says.len(), 1);
    // Nor before it is known which there are: one that is not there would
    // be downloaded.
    let mut model = with_capri();
    model.voice.engines = engines::State::default();
    let says = press(&mut model, 0);
    assert!(says[0].starts_with("say 1 Give me a second"), "{says:?}");
    assert_eq!(says.len(), 1);
}

#[test]
fn she_does_not_talk_into_a_threads_microphone() {
    let speak = |model: &mut Model| {
        let pressed = Message::Voice(VoiceMessage::Pressed(LOGIN));
        told(&update(model, 0, pressed).effects)
    };
    // She is cut off.
    let mut model = with_capri();
    ask(&mut model, 0, 1, "What's up?");
    answer(&mut model, 0, 1, "All quiet.");
    assert_eq!(speak(&mut model), ["quiet", "start 2"]);
    assert_eq!(phase(&model), None);

    // What comes meanwhile waits until the microphone is closed.
    let mut model = with_capri();
    ask(&mut model, 0, 1, "What's up?");
    assert_eq!(speak(&mut model), ["start 2"]);
    hear(&mut model, 0, 2, News::Recording);
    assert_eq!(tick(&mut model, PATIENCE), [""; 0]);
    assert_eq!(answer(&mut model, PATIENCE, 1, "All quiet."), [""; 0]);
    assert_eq!(speak(&mut model), ["stop(2)", "say 2 All quiet."]);
}

#[test]
fn there_is_one_microphone_for_her_and_the_threads() {
    let mut model = with_capri();
    let speak = |model: &mut Model| {
        let pressed = Message::Voice(VoiceMessage::Pressed(LOGIN));
        told(&update(model, 0, pressed).effects)
    };
    assert_eq!(speak(&mut model), ["start 1"]);
    hear(&mut model, 0, 1, News::Recording);
    assert_eq!(press(&mut model, 0), ["stop(1)", "start 2"]);
    // The thread's words are still the thread's.
    hear(&mut model, 0, 1, words("for the thread"));
    assert_eq!(voice::stage(&model, LOGIN), Some(Stage::Finishing));
    hear(&mut model, 0, 2, News::Recording);
    let mut other = with_capri();
    press(&mut other, 0);
    hear(&mut other, 0, 1, News::Recording);
    assert_eq!(speak(&mut other), ["stop(1)", "down", "start 2"]);
    assert_eq!(
        told(&hear(&mut other, 0, 1, words("What's up?"))),
        ["ask 1"]
    );
}

#[test]
fn she_neither_listens_nor_thinks_without_end() {
    let mut model = with_capri();
    press(&mut model, 0);
    hear(&mut model, 1_000, 1, News::Recording);
    assert_eq!(tick(&mut model, 1_000 + MOST - 1), [""; 0]);
    assert_eq!(tick(&mut model, 1_000 + MOST), ["stop(1)", "down"]);
    let asked = 2 * MOST;
    hear(&mut model, asked, 1, words("What's up?"));

    assert_eq!(tick(&mut model, asked + PATIENCE - 1), [""; 0]);
    assert_eq!(tick(&mut model, asked + PATIENCE), ["say 2 One sec."]);
    assert_eq!(tick(&mut model, asked + PATIENCE + 1_000), [""; 0]);
    // The answer waits for the end of that.
    assert_eq!(answer(&mut model, asked + 5_000, 1, "All quiet."), [""; 0]);
    assert_eq!(spoken(&mut model, 2), ["say 3 All quiet."]);
    spoken(&mut model, 3);

    ask(&mut model, 0, 2, "And now?");
    tick(&mut model, PATIENCE);
    let says = tick(&mut model, GIVES_UP);
    assert_eq!(says[0], "hush");
    assert!(says[1].contains("I can't get my head straight"), "{says:?}");
    assert_eq!(answer(&mut model, GIVES_UP, 4, "Late."), [""; 0]);
    let why = "! Her model did not answer in time.";
    assert_eq!(talk(&model)[2..], ["> And now?", why]);
}

#[test]
fn turned_off_she_does_nothing() {
    let mut model = with_capri();
    press(&mut model, 0);
    let off = Message::Settings(SettingsMessage::CapriTurned(false));
    assert_eq!(told(&update(&mut model, 0, off).effects), ["drop(1)"]);
    assert_eq!(press(&mut model, 0), [""; 0]);
    assert_eq!(phase(&model), None);
}

#[test]
fn a_talk_goes_on_until_nothing_was_said_for_hours() {
    let mut model = with_capri();
    for at in 1..=12 {
        ask(&mut model, 0, at, &format!("Question {at}."));
        let number = 2 * at - 1;
        answer(&mut model, 0, number, &format!("Answer {at}."));
        spoken(&mut model, number + 1);
    }
    let prompt = ask(&mut model, GOES_ON - 1, 13, "Go on.");
    assert!(prompt.contains("Your talk so far:\nHe: Question 3.\nYou: Answer 3.\n"));
    assert!(!prompt.contains("Question 2.") && !prompt.contains("An earlier talk"));

    let mut model = with_capri();
    for at in 1..=5 {
        ask(&mut model, 0, at, &format!("Question {at}."));
        let number = 2 * at - 1;
        answer(&mut model, 0, number, &format!("Answer {at}."));
        spoken(&mut model, number + 1);
    }
    let prompt = ask(&mut model, GOES_ON, 6, "Hey.");
    let (_, earlier) = prompt
        .split_once("An earlier talk of you two, 3h 00m ago.")
        .unwrap();
    assert!(earlier.contains("He: Question 3.") && !earlier.contains("He: Question 2."));
    assert!(!prompt.contains("Your talk so far"));
    capri(&mut model, GOES_ON, CapriMessage::Forgotten);
    assert!(!ask(&mut model, GOES_ON, 7, "Hey.").contains("Question"));
}

#[test]
fn a_talk_goes_on_in_the_next_run_of_the_app() {
    const EPOCH: Millis = 1_790_000_000_000;
    let mut model = with_capri();
    ask(&mut model, 5_000, 1, "How's login?");
    answer(&mut model, 6_000, 1, "It passes.");
    ask(&mut model, 7_000, 2, "And Redis?");
    // The app closes before she answers that.
    let restarted = EPOCH + HOUR;
    let mut next = next_run(&model, EPOCH, restarted);
    assert_eq!(
        talk(&next),
        ["> How's login?", "It passes.", "> And Redis?"]
    );
    let row = next.capri.talk.row(2).unwrap();
    assert_eq!(row.entry.at, 7_000 - HOUR);
    assert!(!row.begins && row.after_hers);
    let prompt = ask(&mut next, 1_000, 1, "So?");
    let so_far = "Your talk so far:\nHe: How's login?\nYou: It passes.\nHe: And Redis?\n";
    assert!(prompt.contains(so_far), "{prompt}");
    assert!(!prompt.contains("An earlier talk"));
    // What a thread asked as they talked ended with the app: she once told
    // of it as if it still waited.
    let (_, after) = prompt.split_once("He: And Redis?\n").unwrap();
    assert!(after.starts_with("What you two said of a thread there was so then"));
    assert!(after.contains("One with no <thread> above is gone from your list"));

    // Hours later it is another one, whichever run they passed in.
    let mut next = next_run(&model, EPOCH, EPOCH + 5 * HOUR);
    let prompt = ask(&mut next, 7_000, 1, "Hey.");
    assert!(prompt.contains("An earlier talk of you two, 5h 00m ago."));
    assert!(!prompt.contains("Your talk so far"));
    let begins = |number| next.capri.talk.row(number).unwrap().begins;
    assert_eq!([0, 1, 2, 3].map(begins), [true, false, false, true]);

    // A run that never had her keeps loading.
    let none: SavedTalk = serde_json::from_str("{}").unwrap();
    assert!(Talk::restored(none, 0).is_empty());
}

#[test]
fn an_entry_that_cannot_be_read_takes_no_other_with_it() {
    let written = r#"{"entries":[{"at":1,"asked":"What's up?"},
        {"at":2,"hummed":"La la."},{"at":3,"said":"All quiet."}]}"#;
    let mut model = with_capri();
    model.capri.talk = Talk::restored(serde_json::from_str(written).unwrap(), 0);
    assert_eq!(talk(&model), ["> What's up?", "All quiet."]);
}

#[test]
fn no_more_is_kept_or_told_than_there_is_room_for() {
    let mut model = with_capri();
    let long = "word ".repeat(10_000);
    for at in 1..=KEPT as u32 {
        ask(&mut model, 0, at, &format!("Question {at}."));
        answer(&mut model, 0, 2 * at - 1, &long);
        spoken(&mut model, 2 * at);
    }
    let kept = &model.capri.talk;
    assert_eq!(kept.numbers(), 400..800);
    assert_eq!(talk(&model)[0], "> Question 201.");
    assert!(kept.row(399).is_none() && kept.row(400).unwrap().begins);
    let written = serde_json::to_string(&kept.saved(0)).unwrap();
    assert!(written.len() < 1_000_000, "{}", written.len());

    let number = KEPT as u32 + 1;
    let prompt = ask(&mut model, 0, number, "And now?");
    let (_, so_far) = prompt.split_once("Your talk so far:").unwrap();
    assert!(so_far.len() < 11_000, "{}", so_far.len());
}

#[test]
fn a_question_without_an_answer_stays_in_the_talk() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "How's login?");
    capri(
        &mut model,
        0,
        CapriMessage::Answered(1, Err("Overloaded".into())),
    );
    // This one is cut off by the next.
    ask(&mut model, 0, 2, "Try again.");
    let prompt = ask(&mut model, 0, 3, "No, Redis.");
    let so_far = "He: How's login?\n(You could not answer that.)\nHe: Try again.\n";
    assert!(prompt.contains(so_far), "{prompt}");
    // Why is for the user to read.
    assert!(!prompt.contains("Overloaded"));
}

#[test]
fn what_is_forgotten_gets_no_answer_and_is_not_kept() {
    let mut model = with_capri();
    ask(&mut model, 0, 1, "What's up?");
    model.capri.talk.top = Some(0);
    let forgotten = update(&mut model, 0, Message::Capri(CapriMessage::Forgotten));
    assert!(forgotten.effects.contains(&Effect::SaveTalk));
    assert_eq!(told(&forgotten.effects), ["hush"]);
    answer(&mut model, 0, 1, "All quiet.");
    assert!(model.capri.talk.is_empty() && model.capri.talk.top.is_none());
    assert_eq!(talk(&next_run(&model, 0, 0)), [""; 0]);
}

/// What she is told of the thread called `title`.
fn told_of<'a>(prompt: &'a str, title: &str) -> &'a str {
    let begins = format!("<thread title=\"{title}\"");
    let from = prompt
        .find(&begins)
        .unwrap_or_else(|| panic!("{title}: {prompt}"));
    let rest = &prompt[from..];
    &rest[..rest.find("</thread>").unwrap()]
}

#[test]
fn she_tells_of_a_folder_that_brings_code_and_that_only_he_can_answer() {
    let mut model = with_capri();
    let brought = crate::agent::Brought {
        files: ".omp/extensions/a.ts (extension)".into(),
        mark: "a".into(),
        why: "It runs.".into(),
    };
    report(&mut model, LOGIN, [Event::Brings(brought)]);
    let prompt = ask(&mut model, 0, 1, "What's up?");
    let login = told_of(&prompt, "Fix login");
    assert!(login.contains("It waits for him to allow something"));
    assert!(login.contains("only he can say in the app"), "{login}");
    assert!(login.contains("\n.omp/extensions/a.ts (extension)\n"));
}

#[test]
fn she_is_told_what_each_thread_does_and_waits_for() {
    let mut model = with_capri();
    let prompt = ask(&mut model, 0, 1, "What's up?");
    let login = told_of(&prompt, "Fix login");
    assert!(
        login.contains("project=\"harbor\">\nIt works, for "),
        "{login}"
    );
    assert!(login.contains("Agent: I will look at it first.\n* Read src/auth/callback.ts\n"));
    let opus = told_of(&prompt, "Gapless playback of Opus");
    assert!(
        opus.contains("It waits for him to allow something, for "),
        "{opus}"
    );
    assert!(opus.contains("(Running). What that would do is exactly this:\ncargo test"));
    let limits = told_of(&prompt, "Rate limit the token endpoint");
    assert!(limits.contains("It asks him: What should a client over the limit get?\n- Error at"));
    let chart = told_of(&prompt, "Chart axis");
    assert!(
        chart.contains("It is finished and he has not looked yet, for 11m 00s."),
        "{chart}"
    );
    // How the turn ended is told, and not each step on the way.
    assert!(chart.contains("That is all.") && !chart.contains("callback.ts"));
    let redis = told_of(&prompt, "Move sessions to Redis");
    assert!(redis.contains("It failed: The provider is overloaded."));
    // Three days old, and nothing of it is news.
    assert!(!prompt.contains("Release notes for 2.4"));
    assert!(
        prompt.contains("(3 other threads are not listed here.)"),
        "{prompt}"
    );
    // No more than the last turns of sixty.
    let flaky = told_of(&prompt, "Flaky checkout test");
    assert_eq!(flaky.matches("He wrote:").count(), 3);
}

#[test]
fn she_knows_by_name_what_was_archived_lately() {
    let mut model = with_capri();
    threads(&mut model, ThreadMessage::Archived(LOGIN));
    let prompt = ask(&mut model, 2_000, 1, "What does login want?");
    // Else she takes the request of another thread for its own.
    let login = told_of(&prompt, "Fix login");
    assert!(login.contains("He archived it: it does nothing and asks nothing any more."));
    assert!(!login.contains("Agent:"), "{login}");
    // Not for ever.
    let prompt = ask(&mut model, 13 * HOUR, 2, "And now?");
    assert!(!prompt.contains("Fix login"), "{prompt}");
}

#[test]
fn what_is_out_of_the_way_is_no_business_of_hers() {
    let mut model = with_capri();
    let put = |model: &mut Model, message| {
        update(model, 0, Message::Aside(message));
    };
    aside::settle(&mut model, LOGIN);
    aside::snooze(&mut model, OPUS, HOUR);
    let prompt = ask(&mut model, 0, 1, "What's up?");
    // Asked for one of them, she once told of the next best thread as if it
    // were that: she knows their names, and that alone.
    let login = told_of(&prompt, "Fix login");
    assert!(login.contains("He settled it: ") && !login.contains("Agent:"));
    let opus = told_of(&prompt, "Gapless playback of Opus");
    assert!(opus.contains("He snoozed it ") && !opus.contains("cargo test"));
    assert!(opus.contains("still waits for his answer") && !login.contains("still waits"));
    // Nor are they counted.
    assert!(prompt.contains("(3 other threads are not listed here.)"));
    put(&mut model, AsideMessage::Due(HOUR));
    let prompt = ask(&mut model, 0, 2, "And now?");
    assert!(told_of(&prompt, "Gapless playback of Opus").contains("cargo test"));
    assert!(!told_of(&prompt, "Fix login").contains("Agent:"));
}

#[test]
fn she_is_told_of_the_last_steps_with_what_came_of_them() {
    let mut model = with_capri();
    let thread = model.threads.get_mut(&LOGIN).unwrap();
    let mut run = |number, line: &str, output: &str, succeeded| {
        let call = CallId(number);
        let line = line.to_owned().into();
        for event in [
            Event::ToolStarted {
                call,
                tool: Tool::Command { line },
            },
            Event::ToolOutput {
                call,
                output: output.to_owned(),
            },
            Event::ToolEnded { call, succeeded },
        ] {
            thread.apply(0, event);
        }
    };
    for number in 0..12 {
        run(number, &format!("step {number}"), "", true);
    }
    run(20, "cargo test", "running 9 tests\n2 failed\n\n", false);
    let step = |text: &'static str, state| PlanStep {
        text: text.into(),
        state,
    };
    let plan = vec![
        step("Find it", StepState::Done),
        step("Mend it", StepState::Doing),
    ];
    thread.apply(0, Event::PlanChanged(plan));
    let long = format!("Begins {}ends.", "\u{e9} ".repeat(9_000));
    thread.apply(0, Event::TextChunk(long));

    let prompt = ask(&mut model, HOUR, 1, "How's login?");
    let login = told_of(&prompt, "Fix login");
    assert!(login.contains("It did 14 steps so far"), "{login}");
    assert!(login.contains("* Ran step 3\n") && !login.contains("* Ran step 2\n"));
    assert!(login.contains("* Ran cargo test (failed): 2 failed\n"));
    assert!(login.contains("Its plan: 1 of 2 done, now \"Mend it\""));
    assert!(login.contains("Agent: Begins \u{e9}") && login.contains("ends.\n"));
    assert!(login.len() < 4_000, "{}", login.len());
}

#[test]
fn what_was_said_before_this_run_is_read_as_she_is_asked() {
    let mut model = with_capri();
    for thread in model.threads.values_mut() {
        thread.known = Known::Unread;
    }
    let read = |effects: Vec<Effect>| {
        let orders = effects.into_iter().filter(|effect| {
            matches!(effect, Effect::Order(of) if matches!(of.command, Command::Remember(_)))
        });
        orders.count()
    };
    let pressed = Message::Capri(CapriMessage::Pressed);
    let first = update(&mut model, 0, pressed).effects;
    assert_eq!(read(first), 4);
    hear(&mut model, 0, 1, News::Recording);
    press(&mut model, 0);
    let asked = hear(&mut model, 0, 1, words("What's up?"));
    let Some(Effect::Capri(Order::Ask(question))) = asked.first() else {
        panic!("{asked:?}");
    };
    assert!(
        question
            .prompt
            .contains("What was said in it before is not loaded yet.")
    );
}

/// The thread asks to be allowed `tool`, at `at`.
fn wants(model: &mut Model, thread: ThreadId, at: Millis, tool: Tool) {
    let asked = ApprovalRequest {
        request: RequestId(77),
        call: None,
        tool,
        reason: SharedString::default(),
        always: false,
    };
    let thread = model.threads.get_mut(&thread).unwrap();
    thread.apply(at, Event::ApprovalAsked(asked));
}

#[test]
fn she_is_told_all_that_is_asked_to_be_allowed() {
    let asks = |tool| {
        let mut model = with_capri();
        wants(&mut model, LOGIN, HOUR, tool);
        let prompt = ask(&mut model, HOUR + 5_000, 1, "What does login want?");
        told_of(&prompt, "Fix login").to_owned()
    };
    let deletes = asks(Tool::Other {
        name: "github_delete".into(),
        about: "repo: acme/production".into(),
    });
    assert!(deletes.contains("github_delete repo: acme/production"));
    // It waits since it asked, whenever its turn began.
    assert!(
        deletes.contains("It waits for him to allow something, for 5s."),
        "{deletes}"
    );

    let command = |filler: usize| {
        let filler = "echo ok; ".repeat(filler);
        Tool::Command {
            line: format!("{filler}rm -rf ~/work; {filler}").into(),
        }
    };
    let long = asks(command(300));
    assert!(long.contains("rm -rf ~/work") && !long.contains("read it himself"));
    let longer = asks(command(2_000));
    assert!(longer.contains("You were not told all of this step"));

    let files = ["a.rs", "b.rs", "c.rs"].map(crate::agent::FileDiff::named);
    assert!(asks(Tool::Edit(files.into())).contains("a.rs\nb.rs\nc.rs\n"));
}

#[test]
fn one_that_waits_is_never_left_out_for_what_is_newer() {
    let mut model = with_capri();
    for number in 0..20 {
        let id = ThreadId(100 + number);
        let desk = model.desk(LOGIN).unwrap().clone();
        let mut thread = Thread::new(id, desk, HOUR);
        thread.prompted(HOUR, format!("New {number}").into(), Vec::new());
        thread.apply(HOUR, Event::TurnEnded(TurnOutcome::Finished));
        model.threads.insert(id, thread);
    }
    let prompt = ask(&mut model, HOUR, 1, "Anybody need me?");
    let (_, first) = prompt.split_once("</you>\n").unwrap();
    assert!(first.starts_with("<thread title=\"Gapless playback of Opus\""));
    told_of(&prompt, "Rate limit the token endpoint");
    assert!(
        prompt.contains("(20 other threads are not listed here.)"),
        "{prompt}"
    );
}

#[test]
fn she_knows_how_she_is_set_now() {
    let mut model = with_capri();
    let prompt = ask(&mut model, 0, 1, "How do I wake you?");
    let about = |prompt: &str| prompt.split_once("</you>").unwrap().0.to_owned();
    let you = about(&prompt);
    assert!(you.contains("Alt and the backtick") && !you.contains("it does nothing now"));
    assert!(you.contains("volume is at 20 percent now"), "{you}");
    assert!(you.contains("You think with Opus,") && you.contains("into text is Whisper Base,"));
    assert!(you.contains("the last 400 things of it, and stays when the app closes."));
    assert!(
        you.contains("for 60 seconds at most. You remember the last 10 exchanges. After 3 hours")
    );

    let volume = Message::Settings(SettingsMessage::VolumeChosen(65));
    update(&mut model, 0, volume);
    let chosen = SettingsMessage::CapriModelChosen("google/flash".into());
    update(&mut model, 0, Message::Settings(chosen));
    capri(&mut model, 0, CapriMessage::KeyTold(false));
    let you = about(&ask(&mut model, 0, 2, "And now?"));
    assert!(you.contains("at 65 percent now") && you.contains("You think with Gemini Flash,"));
    assert!(you.contains("The system did not give the app that key"));
    assert!(you.contains("one long note as one finished.") && you.contains("and off now."));
    let tells = SettingsMessage::CapriTellsChosen(true);
    update(&mut model, 0, Message::Settings(tells));
    let you = about(&ask(&mut model, 0, 3, "Do you tell me what finished?"));
    assert!(you.contains("you say so by yourself") && !you.contains("one long note"));
}
