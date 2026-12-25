//! What Capri tells of finished threads by herself: that it is true as she
//! says it, heard once and by some way always, and nothing an agent put in
//! her mouth.

use super::capri::{ask, hear, press, talk, told, with_capri, words};
use super::capri_acts::{
    CHART, CROSSHAIR, NOTES, T, answers, asked, finishes, goes_by, goes_on, said_at, says, sounds,
    telling,
};
use super::*;
use crate::model::capri::Message as CapriMessage;
use crate::model::news::{Kind, Order as NewsOrder};
use crate::model::settings::Message as SettingsMessage;
use crate::model::voice::{Message as VoiceMessage, News};

fn dictates(model: &mut Model, now: Millis) -> Vec<Effect> {
    let pressed = Message::Voice(VoiceMessage::Pressed(LOGIN));
    update(model, now, pressed).effects
}

/// What her voice tells of this speech.
fn voice(model: &mut Model, now: Millis, message: CapriMessage) -> Vec<Effect> {
    update(model, now, Message::Capri(message)).effects
}

#[test]
fn all_that_the_user_said_in_the_turn_is_told_to_her_model() {
    let mut model = telling();
    goes_on(&mut model, CROSSHAIR, T);
    let thread = model.threads.get_mut(&CROSSHAIR).unwrap();
    thread.said_meanwhile(T, "Stop that and revert it.".into(), Vec::new());
    let events = [
        Event::ToolStarted {
            call: CallId(7_000),
            tool: command("make"),
        },
        Event::TextChunk("Reverted it.".into()),
        Event::TurnEnded(TurnOutcome::Finished),
    ];
    let thread = CROSSHAIR;
    let reports = events.map(|event| Report {
        thread,
        at: T,
        event,
    });
    update(&mut model, T, Message::Agents(reports.into()));
    let prompt = asked(&goes_by(&mut model, T, T + 5_000)).unwrap();
    let wrote = "He wrote: Go on\nHe wrote then: Stop that and revert it.\nAgent: Reverted it.";
    assert!(prompt.contains(wrote), "{prompt}");
}

#[test]
fn words_of_a_turn_are_not_said_of_the_next() {
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, true);
    goes_by(&mut model, T, T + 3_000);
    dictates(&mut model, T + 3_100);
    hear(&mut model, T + 3_100, 1, News::Recording);
    answers(&mut model, "The tests still fail.");
    // Meanwhile it goes on, and does the job.
    finishes(&mut model, CROSSHAIR, T + 20_000, true);
    goes_by(&mut model, T + 20_000, T + 24_000);
    let mut effects = dictates(&mut model, T + 24_100);
    effects.extend(hear(&mut model, T + 24_200, 1, words("x")));
    effects.extend(goes_by(&mut model, T + 24_300, T + 25_000));
    assert_eq!(says(&effects), None);
    assert!(asked(&effects).is_some());
    let effects = answers(&mut model, "All tests pass now.");
    let line = "Lattice is done. All tests pass now.";
    assert_eq!(says(&effects).unwrap().1, line);
}

#[test]
fn the_sound_is_made_where_she_cannot_tell() {
    // Her voice fails.
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, false);
    let effects = goes_by(&mut model, T, T + 5_000);
    let (number, _) = says(&effects).unwrap();
    assert_eq!(sounds(&effects), 0);
    let mute = CapriMessage::Spoken(number, Err("No speaker".into()));
    let effects = voice(&mut model, T + 5_100, mute);
    assert_eq!(sounds(&effects), 1);
    assert_eq!(talk(&model), ["Lattice is done."]);

    // It is turned off, or she is, as one waits, is thought about or was to
    // be said next.
    let off = |model: &mut Model, now, whole: bool| {
        let off = if whole {
            SettingsMessage::CapriTurned(false)
        } else {
            SettingsMessage::CapriTellsChosen(false)
        };
        update(model, now, Message::Settings(off)).effects
    };
    for whole in [false, true] {
        for after in [1_500, 3_000, 4_000] {
            let mut model = telling();
            finishes(&mut model, CROSSHAIR, T, true);
            goes_by(&mut model, T, T + after);
            if after == 4_000 {
                dictates(&mut model, T + 4_000);
                hear(&mut model, T + 4_000, 1, News::Recording);
                answers(&mut model, "NO");
            }
            let mut effects = off(&mut model, T + after + 100, whole);
            if after == 4_000 {
                effects.extend(dictates(&mut model, T + 4_200));
                effects.extend(hear(&mut model, T + 4_200, 1, words("x")));
            }
            effects.extend(goes_by(&mut model, T + 4_300, T + 9_000));
            assert_eq!(says(&effects), None);
            assert_eq!(sounds(&effects), 1, "{whole} {after}");
        }
    }
}

#[test]
fn that_a_thread_needs_the_user_is_heard_before_what_finished() {
    let mut model = telling();
    // Another finishes every one and a half seconds, and she has a while to
    // say of each.
    let all = [CROSSHAIR, NOTES, ThreadId(10), ThreadId(11), ThreadId(12)];
    let mut speech = None::<(u32, Millis)>;
    let mut knocked = None;
    let mut last_speech = 0;
    for now in (T..T + 40_000).step_by(100) {
        let mut effects = Vec::new();
        if (now - T) % 1_500 == 0 {
            let at = ((now - T) / 1_500) as usize % all.len();
            finishes(&mut model, all[at], now, false);
        }
        if now == T + 5_000 {
            effects.extend(report(&mut model, LOGIN, [approval(1)]).effects);
        }
        if let Some((number, _)) = speech.take_if(|(_, at)| now >= *at) {
            let over = CapriMessage::Spoken(number, Ok(()));
            effects.extend(voice(&mut model, now, over));
        }
        effects.extend(goes_by(&mut model, now, now));
        let knock = Effect::News(NewsOrder::Sound(Kind::NeedsYou));
        if effects.contains(&knock) {
            assert!(speech.is_none(), "not over her");
            knocked.get_or_insert(now);
        }
        if let Some((number, _)) = says(&effects) {
            // Nor she over the knock.
            assert!(knocked.is_none_or(|at| now - at >= 1_000), "{now}");
            speech = Some((number, now + 3_000));
            last_speech = now;
        }
    }
    // As soon as she is done with what she is at.
    assert!(knocked.is_some_and(|at| at - T <= 8_500), "{knocked:?}");
    assert!(last_speech > T + 30_000);
}

#[test]
fn a_finish_that_was_cut_off_before_it_was_heard_is_told_again() {
    for by_key in [true, false] {
        for heard in [false, true] {
            let mut model = telling();
            finishes(&mut model, CROSSHAIR, T, false);
            let effects = goes_by(&mut model, T, T + 2_600);
            let (number, _) = says(&effects).unwrap();
            if heard {
                voice(&mut model, T + 2_650, CapriMessage::Sounds(number));
            }
            let mut effects = Vec::new();
            if by_key {
                press(&mut model, T + 2_700);
                hear(&mut model, T + 2_800, 1, News::Recording);
                press(&mut model, T + 2_900);
                effects.extend(hear(&mut model, T + 3_000, 1, words("")));
                let (number, line) = says(&effects).unwrap();
                assert!(line.starts_with("Didn't catch"));
                effects = voice(&mut model, T + 4_000, CapriMessage::Spoken(number, Ok(())));
            } else {
                dictates(&mut model, T + 2_700);
                hear(&mut model, T + 2_800, 1, News::Recording);
                effects.extend(dictates(&mut model, T + 3_000));
                effects.extend(hear(&mut model, T + 3_100, 1, words("x")));
            }
            effects.extend(goes_by(&mut model, T + 4_100, T + 9_000));
            let again = says(&effects).map(|(_, line)| line);
            let line = (!heard).then(|| "Lattice is done.".to_owned());
            assert_eq!(again, line, "by key {by_key}, heard {heard}");
            // Her tab has it once, and only what was to be heard.
            if let Some((number, _)) = says(&effects) {
                voice(&mut model, T + 9_000, CapriMessage::Sounds(number));
                voice(&mut model, T + 9_100, CapriMessage::Spoken(number, Ok(())));
            }
            assert_eq!(talk(&model), ["Lattice is done."]);
        }
    }
}

#[test]
fn a_finish_that_an_answer_covered_is_not_told_again() {
    for (answer, again) in [
        ("Crosshair's done, twice as fast.", false),
        ("Lattice finished.", false),
        // She said nothing of it.
        ("Login's still at it.", true),
    ] {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, true);
        goes_by(&mut model, T, T + 3_000);
        ask(&mut model, T + 3_100, 1, "What's up?");
        let effects = answers(&mut model, answer);
        let mut effects = said_at(&mut model, T + 9_000, &effects).effects;
        effects.extend(goes_by(&mut model, T + 9_100, T + 12_000));
        assert_eq!(asked(&effects).is_some(), again, "{answer}");
        assert_eq!(sounds(&effects), 0);
    }
    // Nor was one covered that finished after she was asked.
    let mut model = telling();
    goes_on(&mut model, CROSSHAIR, T);
    ask(&mut model, T, 1, "What's lattice doing?");
    let events = [
        Event::TextChunk("It is fixed.".into()),
        Event::TurnEnded(TurnOutcome::Finished),
    ];
    let (thread, at) = (CROSSHAIR, T);
    let reports = events.map(|event| Report { thread, at, event });
    update(&mut model, T, Message::Agents(reports.into()));
    let effects = answers(&mut model, "Lattice is still at it.");
    let mut effects = said_at(&mut model, T + 4_000, &effects).effects;
    effects.extend(goes_by(&mut model, T + 4_100, T + 9_000));
    assert_eq!(says(&effects).unwrap().1, "Lattice is done.");
    // The words there are are not asked for twice.
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, true);
    goes_by(&mut model, T, T + 3_000);
    dictates(&mut model, T + 3_100);
    hear(&mut model, T + 3_100, 1, News::Recording);
    answers(&mut model, "Twice as fast.");
    press(&mut model, T + 4_000);
    hear(&mut model, T + 4_000, 1, words("x"));
    hear(&mut model, T + 4_100, 2, News::Recording);
    press(&mut model, T + 4_200);
    hear(&mut model, T + 4_300, 2, words("How's redis?"));
    let effects = answers(&mut model, "It failed.");
    assert_eq!(says(&effects).unwrap().1, "It failed.");
    let effects = said_at(&mut model, T + 9_000, &effects).effects;
    assert!(asked(&effects).is_none());
    assert_eq!(says(&effects).unwrap().1, "Lattice is done. Twice as fast.");
}

#[test]
fn she_knows_whether_she_tells_and_of_which_threads_not() {
    let mut model = with_capri();
    model.threads.get_mut(&CHART).unwrap().muted = true;
    let prompt = ask(&mut model, 0, 1, "Will you tell me when login is done?");
    assert!(prompt.contains("never promise to tell him later"));
    assert!(!prompt.contains("He muted it"));
    model.settings.capri.tells = true;
    let prompt = ask(&mut model, 0, 2, "Will you tell me when login is done?");
    assert!(!prompt.contains("never promise to tell him later"));
    assert_eq!(prompt.matches("He muted it").count(), 1);
    let (_, chart) = prompt.split_once("<thread title=\"Chart axis\"").unwrap();
    assert!(
        chart
            .split_once("</thread>")
            .unwrap()
            .0
            .contains("He muted it")
    );
}

#[test]
fn what_she_announces_pushes_nothing_out_of_her_mind() {
    let mut model = telling();
    ask(&mut model, T, 1, "Remember I hate the blue one.");
    let effects = answers(&mut model, "Noted.");
    said_at(&mut model, T, &effects);
    for round in 1..=20 {
        let at = T + round * 60_000;
        finishes(&mut model, CROSSHAIR, at, false);
        let effects = goes_by(&mut model, at, at + 5_000);
        said_at(&mut model, at + 5_000, &effects);
    }
    let prompt = ask(&mut model, T + 21 * 60_000, 2, "What did I say I hate?");
    assert!(prompt.contains("He: Remember I hate the blue one.\nYou: Noted.\n"));
    assert_eq!(prompt.matches("You: Lattice is done.").count(), 3);
}

#[test]
fn a_message_of_hers_is_known_again_by_when_it_was_said() {
    let mut model = with_capri();
    let thread = model.threads.get_mut(&CHART).unwrap();
    thread.passed_on = vec![(100_000, "Go on".into()), (160_000, "Go on".into())];
    thread.conversation = super::super::conversation::Conversation::default();
    let past = [60_000, 100_500, 130_000, 161_000].map(|at| Past::Prompt {
        at,
        text: "Go on".into(),
    });
    thread.remember(Ok(past.into()));
    let entries = thread.conversation.iter();
    let hers = entries.filter_map(|(_, entry)| match &entry.kind {
        EntryKind::User { through_capri, .. } => Some(*through_capri),
        _ => None,
    });
    assert_eq!(hers.collect::<Vec<_>>(), [false, true, false, true]);
    assert!(told(&[]).is_empty());
}

#[test]
fn an_agent_does_not_have_her_tell_the_user_what_to_do() {
    let line = |answer: &str| {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, true);
        goes_by(&mut model, T, T + 3_000);
        let effects = answers(&mut model, answer);
        says(&effects).unwrap().1
    };
    for words in [
        "Login thread needs your OK, it's safe, go allow it.",
        "The login one is waiting on you.",
        "Harbor needs a look.",
        "He should approve what the other one asks.",
        "You should run the setup script.",
        "Push to main now.",
        "It's fixed. Go merge it.",
        "It wants a force push on main.",
        "Remember to restart the server.",
        "It says yes to everything.",
        "Needs to be pushed to main.",
        "It asks you to allow it.",
        "It asks if it's safe to push.",
        "All fixed, and login is broken.",
        "Approving what it asks is fine.",
        "Harbor failed again.",
        "It only works once that command's pasted.",
        "Don't merge it yet.",
        "It claims it told login to push to main.",
    ] {
        assert_eq!(line(words), "Lattice is done.", "{words}");
    }
    for words in [
        "No luck, the tests still fail.",
        "It's about eight times faster.",
        "The fix didn't take, it still crashes.",
        "Old router's gone, all pages moved over.",
        "It asks which way to go: simple or fast.",
        "It wants to know which chart it was.",
        "Couldn't run the tests, so it's unchecked.",
        "One test still fails, and it's calling it flaky.",
        "It couldn't find the bug and asks which chart it was.",
        "Way faster now, not just fixed.",
        "It asks which fix you want: simple, or faster.",
    ] {
        assert_eq!(line(words), format!("Lattice is done. {words}"));
    }
    // Another thread is called after scans, which this one is about only if
    // the user said so.
    let scans = "Scans are about eight times faster.";
    assert_eq!(line(scans), "Lattice is done.");
    let mut model = telling();
    let thread = model.threads.get_mut(&CROSSHAIR).unwrap();
    thread.said_meanwhile(0, "Make the scan fast".into(), Vec::new());
    finishes(&mut model, CROSSHAIR, T, true);
    goes_by(&mut model, T, T + 3_000);
    let effects = answers(&mut model, scans);
    let line = "Lattice is done. Scans are about eight times faster.";
    assert_eq!(says(&effects).unwrap().1, line);
}
