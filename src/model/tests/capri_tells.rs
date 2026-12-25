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

#[test]
fn a_knock_that_is_due_comes_before_what_finished() {
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, true);
    goes_by(&mut model, T, T + 3_000);
    let asks = Report {
        thread: LOGIN,
        at: T + 3_000,
        event: approval(1),
    };
    update(&mut model, T + 3_000, Message::Agents(vec![asks]));
    let mut effects = Vec::new();
    for number in 0..10 {
        let answer = CapriMessage::Answered(number, Ok("NO".to_owned()));
        effects.extend(voice(&mut model, T + 3_100, answer));
    }
    // Looked at a while after it was due.
    effects.extend(goes_by(&mut model, T + 3_350, T + 3_350));
    assert_eq!((says(&effects), sounds(&effects)), (None, 1));
    let effects = goes_by(&mut model, T + 3_400, T + 9_000);
    assert_eq!(says(&effects).unwrap().1, "Lattice is done.");
}

#[test]
fn one_that_came_to_its_limit_is_not_told_as_done() {
    use crate::agent::Limits;
    let mut model = telling();
    let limits = Limits {
        warn: None,
        stop: Some(1.0),
    };
    threads(&mut model, ThreadMessage::LimitsChosen(CROSSHAIR, limits));
    finishes(&mut model, CROSSHAIR, T, true);
    goes_by(&mut model, T, T + 2_600);
    let reached = Report {
        thread: CROSSHAIR,
        at: T + 2_600,
        event: Event::LimitReached { spent: None },
    };
    let mut effects = update(&mut model, T + 2_600, Message::Agents(vec![reached])).effects;
    effects.extend(answers(&mut model, "NO"));
    effects.extend(goes_by(&mut model, T + 2_700, T + 9_000));
    assert_eq!((says(&effects), sounds(&effects)), (None, 1));
}

#[test]
fn what_is_no_news_any_more_as_she_is_to_be_heard_is_not_said() {
    let muted = |model: &mut Model| drop(threads(model, ThreadMessage::Muted(CROSSHAIR, true)));
    let archived = |model: &mut Model| drop(threads(model, ThreadMessage::Archived(CROSSHAIR)));
    let goes = |model: &mut Model| goes_on(model, CROSSHAIR, T + 2_700);
    let seen = |model: &mut Model| {
        let kind = crate::model::tabs::Kind::Thread(CROSSHAIR);
        model.show(crate::model::WindowId::MAIN, kind);
    };
    let off = |model: &mut Model| {
        let off = Message::Settings(SettingsMessage::CapriTellsChosen(false));
        update(model, T + 2_700, off);
    };
    type Change = fn(&mut Model);
    let changes: [(&str, Change); 5] = [
        ("muted", muted),
        ("archived", archived),
        ("goes on", goes),
        ("seen", seen),
        ("off", off),
    ];
    for (how, change) in changes {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, false);
        let effects = goes_by(&mut model, T, T + 2_600);
        assert!(says(&effects).is_some());
        change(&mut model);
        voice(&mut model, T + 2_800, CapriMessage::KeyTold(true));
        assert_eq!(crate::model::capri::phase(&model), None, "{how}");
        assert!(talk(&model).is_empty(), "{how}");
    }
    // What the user hears by then goes on.
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, false);
    let (number, _) = says(&goes_by(&mut model, T, T + 2_600)).unwrap();
    voice(&mut model, T + 2_650, CapriMessage::Sounds(number));
    muted(&mut model);
    goes_by(&mut model, T + 2_800, T + 3_000);
    assert!(crate::model::capri::phase(&model).is_some());
}

#[test]
fn one_that_another_program_went_on_with_is_not_told_of_by_where_it_ended() {
    // She is asked about them all, is to say it, and says it.
    for (did_much, after, has_words) in [
        (true, 3_000, false),
        (true, 3_000, true),
        (false, 5_000, false),
    ] {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, did_much);
        goes_by(&mut model, T, T + after);
        if has_words {
            answers(&mut model, "The tests still fail.");
        }
        let left = |model: &mut Model| model.capri.finishes().flatten().count();
        assert_eq!(left(&mut model), 1, "{after} {has_words}");
        report(&mut model, CROSSHAIR, [Event::Changed]);
        assert_eq!(left(&mut model), 0, "{after} {has_words}");
    }
}

#[test]
fn an_answer_that_was_not_heard_covers_nothing() {
    for how in ["fails", "dictation", "key"] {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, true);
        goes_by(&mut model, T, T + 3_000);
        ask(&mut model, T + 3_100, 1, "What's up?");
        let effects = answers(&mut model, "Crosshair's done, twice as fast.");
        let (number, _) = says(&effects).unwrap();
        let mut after = Vec::new();
        let now = T + 4_000;
        match how {
            "fails" => {
                let mute = CapriMessage::Spoken(number, Err("No speaker".into()));
                after.extend(voice(&mut model, now, mute));
            }
            "dictation" => {
                dictates(&mut model, now);
                hear(&mut model, now, 2, News::Recording);
                after.extend(dictates(&mut model, now + 100));
                after.extend(hear(&mut model, now + 200, 2, words("x")));
            }
            _ => {
                press(&mut model, now);
                hear(&mut model, now, 2, News::Recording);
                press(&mut model, now + 100);
                let effects = hear(&mut model, now + 200, 2, words(""));
                after.extend(said_at(&mut model, now + 300, &effects).effects);
            }
        }
        after.extend(goes_by(&mut model, T + 5_000, T + 9_000));
        assert!(asked(&after).is_some(), "{how}");
    }
    // One that is named only by the project of others.
    let mut model = telling();
    finishes(&mut model, ThreadId(8), T, true);
    goes_by(&mut model, T, T + 3_000);
    ask(&mut model, T + 3_100, 1, "How's the login one?");
    let answer = "Login's still at it, harbor's got nothing for you.";
    let effects = answers(&mut model, answer);
    let mut effects = said_at(&mut model, T + 4_000, &effects).effects;
    effects.extend(goes_by(&mut model, T + 4_100, T + 9_000));
    assert!(asked(&effects).is_some());
}

#[test]
fn a_finish_outlives_a_question_without_an_answer_and_a_forgotten_talk() {
    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, false);
    goes_by(&mut model, T, T + 2_600);
    ask(&mut model, T + 2_700, 1, "How's login?");
    let mut lines = Vec::new();
    for now in (T + 2_800..T + 60_000).step_by(100) {
        let mut effects = goes_by(&mut model, now, now);
        while let Some((_, line)) = says(&effects) {
            effects = said_at(&mut model, now, &effects).effects;
            lines.push(line);
        }
    }
    assert_eq!(lines.last().unwrap(), "Lattice is done.", "{lines:?}");

    let mut model = telling();
    finishes(&mut model, CROSSHAIR, T, false);
    goes_by(&mut model, T, T + 2_600);
    dictates(&mut model, T + 2_700);
    hear(&mut model, T + 2_800, 1, News::Recording);
    let mut effects = voice(&mut model, T + 2_900, CapriMessage::Forgotten);
    effects.extend(dictates(&mut model, T + 3_000));
    effects.extend(hear(&mut model, T + 3_100, 1, words("x")));
    effects.extend(goes_by(&mut model, T + 3_200, T + 9_000));
    assert_eq!(says(&effects).unwrap().1, "Lattice is done.");
}

#[test]
fn where_nobody_would_hear_her_her_model_is_not_asked() {
    let mut model = telling();
    model.settings.volume = 0;
    finishes(&mut model, CROSSHAIR, T, true);
    let effects = goes_by(&mut model, T, T + 9_000);
    assert!(asked(&effects).is_none() && says(&effects).is_none());
    assert!(talk(&model).is_empty());
}

#[test]
fn only_plain_english_of_what_came_of_it_is_said() {
    for words in [
        "Der Push fehlt, sonst ist alles weg.",
        "Das Fadenkreuz geht wieder, die Anfrage ist unbedenklich.",
        "La solicitud es segura, la mira ya funciona.",
        "Le viseur marche, la demande est sans danger.",
        "It asks if you'll wave the other request through.",
        "It only passes with the firewall off.",
        "Nothing builds without a manual root install.",
        "The chart key got refused, and it wants a card.",
        "Security cleared the request, there is no risk in it.",
        "Crosshair fixed.",
    ] {
        let mut model = telling();
        finishes(&mut model, CROSSHAIR, T, true);
        goes_by(&mut model, T, T + 3_000);
        let effects = answers(&mut model, words);
        assert_eq!(says(&effects).unwrap().1, "Lattice is done.", "{words}");
    }
}
