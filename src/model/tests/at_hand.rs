//! When the agent of a thread is told to be there for what is typed.

use super::*;
use crate::agent::{Permission, Slash, Slashes, TurnSetup};
use crate::instance::said::Went;
use crate::model::aside::Message as AsideMessage;
use crate::model::chat::retry;
use crate::model::context::Message as ContextMessage;
use crate::model::field::{Field, Message as FieldMessage};
use crate::model::hints::Message as HintMessage;
use crate::model::outside::went;
use crate::model::side_questions;

fn letter(model: &mut Model, now: Millis, thread: ThreadId, text: &str) -> Vec<Effect> {
    let typed = ThreadMessage::DraftChanged(thread, text.to_owned());
    update(model, now, Message::Threads(typed)).effects
}

/// Who is told, and with what.
fn readied(effects: &[Effect]) -> Vec<(ThreadId, &TurnSetup)> {
    let readied = effects.iter().filter_map(|effect| match effect {
        Effect::Order(Order {
            thread,
            command: Command::Ready(setup),
        }) => Some((*thread, setup)),
        _ => None,
    });
    readied.collect()
}

fn told(effects: &[Effect]) -> Vec<ThreadId> {
    readied(effects).into_iter().map(|(id, _)| id).collect()
}

fn said(model: &Model, thread: ThreadId) -> Vec<String> {
    let entries = model.threads[&thread].conversation.iter();
    let texts = entries.filter_map(|(_, entry)| match &entry.kind {
        EntryKind::User { text, .. } => Some(text.to_string()),
        _ => None,
    });
    texts.collect()
}

fn turn(at: Millis, text: &'static str) -> [Past; 3] {
    let event = |event| Past::Event { at, event };
    let text = text.into();
    [
        Past::Prompt { at, text },
        event(Event::TextChunk("Done.".into())),
        event(Event::TurnEnded(TurnOutcome::Finished)),
    ]
}

/// The next run, in which the thread was looked at, and nothing runs for it.
fn looked_at() -> Model {
    let mut model = next_run();
    threads(&mut model, ThreadMessage::Shown(RESTING));
    let past = [turn(1, "One"), turn(2, "Two")].concat();
    let told = [Event::Remembered(Ok(past)), Event::Rests];
    report(&mut model, RESTING, told);
    model
}

/// The next run of the app, which has the thread with a session.
fn next_run() -> Model {
    let mut model = model();
    report(&mut model, RESTING, [Event::SessionNamed("s-1".into())]);
    Model::new(Settings::default(), &model.work(0), 0, None)
}

#[test]
fn a_thread_that_is_only_read_needs_none_and_the_first_letter_does() {
    let mut model = next_run();
    let shown = threads(&mut model, ThreadMessage::Shown(RESTING));
    assert!(matches!(orders(&shown)[..], [Command::Remember(_)]));
    report(&mut model, RESTING, [Event::Remembered(Ok(Vec::new()))]);
    assert!(told(&letter(&mut model, 0, RESTING, " ")).is_empty());
    let first = letter(&mut model, 0, RESTING, "G");
    let [(RESTING, setup)] = readied(&first)[..] else {
        panic!("{first:?}");
    };
    assert_eq!(setup.session.as_deref(), Some("s-1"));
    // It goes some minutes after it was told last, whatever is typed.
    assert!(told(&letter(&mut model, 20_000, RESTING, "Go")).is_empty());
    let later = letter(&mut model, 90_000, RESTING, "Go o");
    assert_eq!(told(&later), [RESTING]);
    // Not there any more, it is needed anew.
    report(&mut model, RESTING, [Event::RunsWith(None)]);
    let anew = letter(&mut model, 91_000, RESTING, "Go on");
    assert_eq!(told(&anew), [RESTING]);
}

#[test]
fn so_does_a_file_and_a_word_that_is_spoken_or_asked_beside_it() {
    let mut model = next_run();
    let files = ThreadMessage::Attached(RESTING, vec!["/tmp/a.png".into()]);
    assert_eq!(told(&threads(&mut model, files).effects), [RESTING]);

    let mut model = next_run();
    model.settings.voice = super::model().settings.voice;
    model.voice = super::model().voice;
    let pressed = crate::model::voice::Message::Pressed(RESTING);
    let heard = update(&mut model, 0, Message::Voice(pressed));
    assert_eq!(told(&heard.effects), [RESTING]);

    let mut model = next_run();
    threads(&mut model, ThreadMessage::AskOnSide(RESTING));
    let side = side_questions::of(&model, RESTING).unwrap();
    assert_eq!(told(&letter(&mut model, 0, side, "W")), [RESTING]);
}

#[test]
fn one_that_works_or_was_never_written_to_is_not_told() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::SessionNamed("s-1".into())]);
    say(&mut model, LOGIN, "Go");
    assert!(told(&letter(&mut model, 0, LOGIN, "And")).is_empty());
    let new = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: None,
    };
    let before: Vec<_> = model.threads.keys().copied().collect();
    threads(&mut model, new);
    let mut all = model.threads.keys().copied();
    let new = all.find(|id| !before.contains(id)).unwrap();
    assert!(told(&letter(&mut model, 0, new, "Hello")).is_empty());
}

#[test]
fn what_is_chosen_while_nothing_runs_is_what_the_next_one_gets() {
    let mut model = next_run();
    let chosen = |model: &mut Model, permission| {
        threads(model, ThreadMessage::PermissionChosen(RESTING, permission))
    };
    chosen(&mut model, Permission::Full);
    threads(&mut model, ThreadMessage::Shown(RESTING));
    // It may have to be asked for the past: with what is chosen by then.
    let lowered = chosen(&mut model, Permission::Ask);
    let [Command::Permit(setup)] = orders(&lowered)[..] else {
        panic!("{:?}", lowered.effects);
    };
    assert_eq!(setup.permission, Permission::Ask);
    report(&mut model, RESTING, [Event::RunsWith(None)]);
    report(&mut model, RESTING, [Event::Remembered(Ok(Vec::new()))]);
    chosen(&mut model, Permission::Edit);
    let asks = update(
        &mut model,
        0,
        Message::Context(ContextMessage::Opened(RESTING)),
    );
    let [Command::TellContext(setup)] = orders(&asks)[..] else {
        panic!("{:?}", asks.effects);
    };
    assert_eq!(setup.permission, Permission::Edit);
}

/// Another program went on with it: it is read anew, and told as this.
fn went_on(model: &mut Model, past: Result<Vec<Past>, SharedString>) -> Outcome {
    let changed = report(model, RESTING, [Event::Changed]);
    let read = orders(&changed);
    assert!(matches!(
        read[..],
        [Command::Remember(_), Command::Ready(_)]
    ));
    report(model, RESTING, [Event::Abreast, Event::Remembered(past)])
}

#[test]
fn a_message_goes_out_after_what_was_said_elsewhere_is_there() {
    let past = || Ok([turn(1, "One"), turn(3, "Another way")].concat());
    // It is looked for with the first letter.
    let mut model = looked_at();
    assert_eq!(told(&letter(&mut model, 0, RESTING, "T")), [RESTING]);
    went_on(&mut model, past());
    assert_eq!(said(&model, RESTING), ["One", "Another way"]);
    assert_eq!(model.threads[&RESTING].desk.draft.text, "T");
    let sent = say(&mut model, RESTING, "Three");
    assert!(matches!(orders(&sent)[..], [Command::Prompt { .. }]));

    // Sent at once, it waits, which is over before anybody is told of it.
    let mut model = looked_at();
    let sent = say(&mut model, RESTING, "Three");
    assert!(matches!(orders(&sent)[..], [Command::Ready(_)]));
    assert_eq!(went(&model, RESTING, 0), Went::Now);
    assert!(orders(&say(&mut model, RESTING, "Four")).is_empty());
    let went = went_on(&mut model, past());
    assert!(matches!(orders(&went)[..], [Command::Prompt { .. }]));
    assert_eq!(said(&model, RESTING), ["One", "Another way", "Three"]);

    // One that is sent as it is read is another than that which waits.
    let mut model = looked_at();
    say(&mut model, RESTING, "Three");
    report(&mut model, RESTING, [Event::Changed]);
    say(&mut model, RESTING, "Four");
    let queue = &model.threads[&RESTING].queue;
    assert_eq!(queue.len(), 2);
    assert_ne!(queue[0].id, queue[1].id);
}

#[test]
fn what_its_agent_has_and_asks_is_still_known_as_it_is_read_anew() {
    let mut model = looked_at();
    letter(&mut model, 2_000, RESTING, "/");
    let wanted = Message::Commands(crate::model::commands::Message::Wanted(RESTING));
    update(&mut model, 2_000, wanted);
    let given = (Permission::Full, crate::agent::Limits::default());
    report(&mut model, RESTING, [Event::RunsWith(Some(given))]);
    let brought = crate::agent::Brought {
        files: "a.ts".into(),
        mark: "a".into(),
        why: "It runs.".into(),
    };
    report(&mut model, RESTING, [Event::Brings(brought)]);
    report(&mut model, RESTING, [Event::Changed]);
    let thread = &model.threads[&RESTING];
    assert_eq!((thread.runs_with, thread.outlives), (Some(given), true));
    assert!(thread.of_folder.is_some());
    // It ends before it tells what can be typed after a slash.
    let ended = report(&mut model, RESTING, [Event::Rests]);
    let asks = |effect: &Effect| matches!(effect, Effect::AskCommands(..));
    assert!(ended.effects.iter().any(asks));
}

fn approval(request: u32) -> Event {
    Event::ApprovalAsked(ApprovalRequest {
        request: RequestId(request),
        call: None,
        tool: Tool::Command { line: "ls".into() },
        reason: SharedString::default(),
        always: false,
    })
}

#[test]
fn a_message_that_is_sent_again_after_its_turn_failed_goes_out_once() {
    let failed = || Event::TurnEnded(TurnOutcome::Failed("No.".into()));
    for (taken, by_hand, words) in [
        (false, false, "continue"),
        (true, false, "continue"),
        (false, true, "continue"),
        (true, true, "continue"),
        // More was said with it.
        (true, true, "continue\n\nBut slowly"),
    ] {
        let mut model = looked_at();
        say(&mut model, RESTING, "continue");
        report(&mut model, RESTING, [Event::Abreast]);
        let refused = (!taken).then_some(Event::NotTaken);
        report(
            &mut model,
            RESTING,
            refused.into_iter().chain([failed(), Event::Rests]),
        );
        if by_hand {
            say(&mut model, RESTING, words);
        } else {
            let (end, _) = model.threads[&RESTING].conversation.last().unwrap();
            let again = retry(&model, RESTING, end).unwrap();
            threads(&mut model, ThreadMessage::Prompted(RESTING, again));
        }
        assert_eq!(model.threads[&RESTING].queue.len(), 1);
        let mut past = turn(1, "One").to_vec();
        if taken {
            let text = "continue".into();
            past.push(Past::Prompt { at: 2_000, text });
            past.push(Past::Event {
                at: 2_000,
                event: failed(),
            });
        }
        past.extend(turn(3_000, "From a terminal"));
        let went = went_on(&mut model, Ok(past));
        let case = format!("{taken} {by_hand} {words}");
        assert!(
            matches!(&orders(&went)[..], [Command::Prompt { text, .. }] if **text == *words),
            "{case}: {went:?}"
        );
        let thread = &model.threads[&RESTING];
        assert!(thread.queue.is_empty(), "{case}");
        assert!(
            thread.desk.draft.is_empty(),
            "{case}: {:?}",
            thread.desk.draft
        );
    }
}

/// What was done to a thread before another program went on with it.
fn lived(model: &mut Model, what: &str) {
    let ended = || Event::TurnEnded(TurnOutcome::Finished);
    match what {
        "looked at" => {}
        "asked" => {
            say(model, RESTING, "Look");
            report(model, RESTING, [Event::Abreast]);
            for request in 1..7 {
                let asked = approval(request);
                report(model, RESTING, [asked]);
                let decided = ThreadMessage::Decided {
                    thread: RESTING,
                    request: RequestId(request),
                    decision: Decision::AllowOnce,
                };
                threads(model, decided);
            }
            report(model, RESTING, [Event::Printed("Much".into()), ended()]);
        }
        "not taken" => {
            say(model, RESTING, "Not there yet");
            let failed = Event::TurnEnded(TurnOutcome::Failed("No.".into()));
            report(model, RESTING, [Event::Abreast, Event::NotTaken, failed]);
            // It comes before what is typed since.
            letter(model, 2_000, RESTING, "And more");
        }
        "set up" => {
            threads(
                model,
                ThreadMessage::PermissionChosen(RESTING, Permission::Edit),
            );
            threads(
                model,
                ThreadMessage::ModelChosen(RESTING, "acme/two".into()),
            );
            threads(model, ThreadMessage::Muted(RESTING, true));
            let files = vec!["/tmp/a.png".into()];
            threads(model, ThreadMessage::Attached(RESTING, files));
            let pasted = FieldMessage::Pasted(RESTING, "line\n".repeat(60));
            update(model, 0, Message::Field(pasted));
        }
        "at its limit" => {
            let limits = crate::agent::Limits {
                stop: Some(1.0),
                ..Default::default()
            };
            threads(model, ThreadMessage::LimitsChosen(RESTING, limits));
            say(model, RESTING, "Spend");
            let reached = Event::LimitReached { spent: Some(1.0) };
            report(model, RESTING, [Event::Abreast, reached, ended()]);
        }
        other => panic!("{other}"),
    }
    report(model, RESTING, [Event::RunsWith(None), Event::Rests]);
}

/// Whatever was done to it, it is the thread that a start of the app has, but
/// for what its agent runs with, which may be there already.
#[test]
fn one_that_another_program_went_on_with_is_as_after_a_start_of_the_app() {
    let past = || Ok([turn(1, "One"), turn(3, "Another way")].concat());
    let type_letter = |model: &mut Model| {
        let typed = format!("{}l", model.threads[&RESTING].desk.draft.text);
        letter(model, 2_000, RESTING, &typed);
    };
    for what in ["looked at", "asked", "not taken", "set up", "at its limit"] {
        let mut model = looked_at();
        lived(&mut model, what);
        let kept = serde_json::to_string(&model.work(0)).unwrap();
        let mut later = Model::new(
            Settings::default(),
            &serde_json::from_str(&kept).unwrap(),
            0,
            None,
        );
        threads(&mut later, ThreadMessage::Shown(RESTING));
        let told = [Event::Remembered(past()), Event::Rests];
        report(&mut later, RESTING, told);
        type_letter(&mut later);
        report(&mut later, RESTING, [Event::Abreast]);

        type_letter(&mut model);
        went_on(&mut model, past());
        let whole = model.whole(RESTING).into_iter().zip(later.whole(RESTING));
        for (now, later) in whole {
            assert_eq!(now, later, "{what}");
        }
    }
}

#[test]
fn what_an_agent_asks_after_that_is_told_as_news() {
    let mut model = looked_at();
    lived(&mut model, "asked");
    letter(&mut model, 2_000, RESTING, "l");
    went_on(&mut model, Ok(turn(1, "One").into()));
    say(&mut model, RESTING, "And now");
    let asked = approval(9);
    report(&mut model, RESTING, [asked]);
    let due = Message::News(crate::model::news::Message::Due);
    let told = update(&mut model, 60_000, due).effects;
    let is_sound = |effect: &Effect| {
        let sound = crate::model::news::Order::Sound(crate::model::news::Kind::NeedsYou);
        *effect == Effect::News(sound)
    };
    assert!(told.iter().any(is_sound), "{told:?}");
}

#[test]
fn one_process_tells_what_can_be_typed_after_a_slash_and_enter_waits_for_it() {
    let slash = |name: &'static str| Slash {
        name: name.into(),
        about: "Does it".into(),
        takes: SharedString::default(),
        skill: false,
    };
    let typed = |model: &mut Model, text: &str| {
        let mut effects = letter(model, 0, RESTING, text);
        let at = text.len() as u32;
        let field = Field {
            selected: Some((at, at)),
            focused: true,
            ..Field::default()
        };
        let moved = Message::Field(FieldMessage::Changed(RESTING, field));
        effects.extend(update(model, 0, moved).effects);
        effects
    };
    let enter = |model: &mut Model| {
        let entered = Message::Hints(HintMessage::Entered(RESTING));
        update(model, 0, entered).effects
    };
    let asks = |effects: &[Effect]| {
        effects
            .iter()
            .any(|of| matches!(of, Effect::AskCommands(..)))
    };

    let mut model = looked_at();
    let first = typed(&mut model, "/");
    assert_eq!(told(&first), [RESTING]);
    assert!(!asks(&first));
    typed(&mut model, "/comp");
    assert!(enter(&mut model).is_empty(), "it is not known what that is");
    let offered = vec![slash("compact")];
    let known = report(
        &mut model,
        RESTING,
        [Event::Abreast, Event::Slashes(Slashes { offered })],
    );
    assert!(orders(&known).is_empty());
    let takes =
        |of: &Effect| matches!(of, Effect::Write(RESTING, written) if written.text == "/compact ");
    assert!(known.effects.iter().any(takes), "{:?}", known.effects);

    // Where that one does not begin after all, they are asked for.
    let mut model = looked_at();
    typed(&mut model, "/");
    let rests = [Event::Abreast, Event::Rests];
    assert!(asks(&report(&mut model, RESTING, rests).effects));
}

#[test]
fn one_that_was_archived_while_it_was_looked_for_sends_what_is_typed_later() {
    let mut model = looked_at();
    letter(&mut model, 0, RESTING, "A");
    threads(&mut model, ThreadMessage::Archived(RESTING));
    let back = AsideMessage::BroughtBack(RESTING);
    update(&mut model, 0, Message::Aside(back));
    let sent = say(&mut model, RESTING, "Go on");
    assert!(matches!(orders(&sent)[..], [Command::Ready(_)]));
    let went = report(&mut model, RESTING, [Event::Abreast]);
    assert!(matches!(orders(&went)[..], [Command::Prompt { .. }]));
}
