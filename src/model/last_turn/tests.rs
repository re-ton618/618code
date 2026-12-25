use super::*;
use crate::agent::{CallId, Event, Limits, News, Past, Report};
use crate::git::{Changed, What};
use crate::model::aside::Message as AsideMessage;
use crate::model::folders::{Message as FolderMessage, wanted};
use crate::model::settings::{Sending, Settings};
use crate::model::thread::Draft;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::{Message as WindowMessage, Page, Region, Since};
use crate::model::{Message as ModelMessage, ProjectId, WindowId, update};

/// They rest in the test world, the first two in one folder.
const TESTS: ThreadId = ThreadId(8);
const REDIS: ThreadId = ThreadId(7);
/// It runs there too.
const LOGIN: ThreadId = ThreadId(1);
const NOTES: ThreadId = ThreadId(12);
const HARBOR: ProjectId = ProjectId(0);

/// What is to be noted or forgotten after the message.
fn asks(model: &mut Model, message: ModelMessage) -> Vec<Effect> {
    let mut effects = update(model, 0, message).effects;
    effects.retain(|effect| matches!(effect, Effect::NoteTurn(_) | Effect::ForgetTurn(_)));
    effects
}

fn one_note(effects: Vec<Effect>) -> Note {
    match &effects[..] {
        [Effect::NoteTurn(note)] => note.clone(),
        _ => panic!("one thing is to be noted: {effects:?}"),
    }
}

fn send(model: &mut Model, thread: ThreadId) -> Vec<Effect> {
    let draft = Draft {
        text: "Go on".to_owned(),
        ..Draft::default()
    };
    asks(
        model,
        ModelMessage::Threads(ThreadMessage::Prompted(thread, draft)),
    )
}

fn tell(model: &mut Model, thread: ThreadId, events: Vec<Event>) -> Vec<Effect> {
    let report = |event| Report {
        thread,
        at: 0,
        event,
    };
    let reports = events.into_iter().map(report).collect();
    asks(model, ModelMessage::Agents(reports))
}

fn finish(model: &mut Model, thread: ThreadId) -> Vec<Effect> {
    tell(model, thread, vec![Event::TurnEnded(TurnOutcome::Finished)])
}

fn runs(number: u32) -> Event {
    Event::ToolStarted {
        call: CallId(number),
        tool: Tool::Command {
            line: "make".into(),
        },
    }
}

/// The folder was noted, as `tree`.
fn is_noted(
    model: &mut Model,
    note: &Note,
    tree: Result<&'static str, &'static str>,
) -> Vec<Effect> {
    let noted = Message::Noted {
        thread: note.thread,
        number: note.number,
        place: note.place.clone(),
        noted: tree.map(Into::into).map_err(Into::into),
    };
    asks(model, ModelMessage::LastTurn(noted))
}

fn trees(model: &Model, thread: ThreadId) -> (SharedString, Option<SharedString>) {
    let noted = noted(model, thread).unwrap().unwrap();
    (noted.began, noted.ended)
}

/// The test world, where nobody else works in the folder of [`NOTES`].
fn world() -> Model {
    let mut model = crate::testing::world();
    finish(&mut model, ThreadId(9));
    model
}

/// The world with a turn of the thread that began and ended.
fn after_a_turn(thread: ThreadId) -> Model {
    let mut model = world();
    let note = one_note(send(&mut model, thread));
    assert!(note.before.is_none() && note.thread == thread);
    is_noted(&mut model, &note, Ok("a"));
    let note = one_note(finish(&mut model, thread));
    assert!(note.before.as_deref() == Some("a") && !note.settles);
    is_noted(&mut model, &note, Ok("b"));
    model
}

#[test]
fn a_turn_is_noted_as_it_begins_and_ends_and_the_next_one_takes_its_place() {
    let mut model = after_a_turn(NOTES);
    model.settings.sending = Sending::Queue;
    assert_eq!(trees(&model, NOTES), ("a".into(), Some("b".into())));
    let place = places(&model);
    let told_of = |model: &Model| told(model, NOTES).unwrap();
    assert!(told_of(&model).ended.is_some() && told_of(&model).notes.is_empty());

    // The last turn is the one that goes on.
    let effects = send(&mut model, NOTES);
    let [Effect::ForgetTurn(gone), Effect::NoteTurn(note)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(place.contains(gone) && note.place != *gone);
    assert!(goes_on(&model, NOTES) && told_of(&model).ended.is_none());
    assert_eq!(status(&model, NOTES), None);

    // What the user says in the middle of it is of the same.
    let note = note.clone();
    is_noted(&mut model, &note, Ok("c"));
    assert_eq!(send(&mut model, NOTES), []);
    assert_eq!(trees(&model, NOTES), ("c".into(), None));

    // Stopped, it gives what ran a moment to end. What waited is not sent.
    let stopped = ModelMessage::Threads(ThreadMessage::Stopped(NOTES));
    let last = one_note(asks(&mut model, stopped));
    assert!(last.settles);
    // It is another's place by the time that is noted.
    let effects = send(&mut model, NOTES);
    assert_eq!(effects[0], Effect::ForgetTurn(last.place.clone()));
    let late = is_noted(&mut model, &last, Ok("d"));
    assert_eq!(late, [Effect::ForgetTurn(last.place)]);
    assert!(noted(&model, NOTES).is_none());
}

#[test]
fn a_message_that_waited_begins_a_turn_as_the_one_before_ends() {
    let mut model = world();
    model.settings.sending = Sending::Queue;
    let first = one_note(send(&mut model, NOTES));
    is_noted(&mut model, &first, Ok("a"));
    assert_eq!(send(&mut model, NOTES), []);
    let effects = finish(&mut model, NOTES);
    assert_eq!(effects[0], Effect::ForgetTurn(first.place));
    assert!(matches!(&effects[1], Effect::NoteTurn(note) if note.before.is_none()));
    assert!(goes_on(&model, NOTES));
}

#[test]
fn a_turn_the_agent_begins_goes_on_from_the_end_of_the_one_before() {
    let mut model = world();
    let note = one_note(send(&mut model, NOTES));
    is_noted(&mut model, &note, Ok("a"));
    let end = one_note(finish(&mut model, NOTES));
    // It may wake before that is noted.
    assert_eq!(tell(&mut model, NOTES, vec![Event::Woke]), []);
    is_noted(&mut model, &end, Ok("b"));
    assert_eq!(trees(&model, NOTES), ("b".into(), None));
    let end = one_note(finish(&mut model, NOTES));
    is_noted(&mut model, &end, Ok("c"));
    assert_eq!(trees(&model, NOTES), ("b".into(), Some("c".into())));

    // After a run of the app, that end is long ago.
    let mut model = again(&model);
    let effects = tell(&mut model, NOTES, vec![Event::Woke]);
    assert!(matches!(&effects[1], Effect::NoteTurn(note) if note.before.is_none()));
}

#[test]
fn a_turn_says_so_if_the_agent_was_faster_than_the_note() {
    let mut model = world();
    for (first, second, is_late) in [(true, false, true), (false, true, false)] {
        let effects = send(&mut model, NOTES);
        let Some(Effect::NoteTurn(note)) = effects.last() else {
            panic!("{effects:?}");
        };
        let read = Tool::Read {
            path: "a.rs".into(),
            lines: None,
        };
        let call = CallId(9_000);
        tell(
            &mut model,
            NOTES,
            vec![Event::ToolStarted { call, tool: read }],
        );
        for (now, number) in [(first, 9_001), (second, 9_002)] {
            if now {
                tell(&mut model, NOTES, vec![runs(number)]);
            }
            if number == 9_001 {
                is_noted(&mut model, note, Ok("a"));
            }
        }
        let notes = told(&model, NOTES).unwrap().notes;
        assert_eq!(!notes.is_empty(), is_late, "{notes:?}");
        finish(&mut model, NOTES);
    }
}

#[test]
fn threads_that_work_in_a_folder_at_once_are_told_of_in_each_other() {
    let mut model = world();
    let notes = |model: &Model, thread| {
        let notes = told(model, thread).unwrap().notes;
        notes.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    // One waits for the user in the same folder, which is to be at work.
    assert!(notes(&model, LOGIN)[0].contains("Rate limit"));
    finish(&mut model, ThreadId(4));
    finish(&mut model, LOGIN);
    send(&mut model, LOGIN);
    assert!(notes(&model, LOGIN).is_empty());
    send(&mut model, TESTS);
    assert!(notes(&model, TESTS)[0].starts_with("\u{201c}Fix login\u{201d} worked in this"));
    assert!(
        notes(&model, LOGIN)
            .iter()
            .any(|note| note.contains("Flaky checkout test"))
    );
    finish(&mut model, TESTS);
    finish(&mut model, LOGIN);
    send(&mut model, REDIS);
    assert!(notes(&model, REDIS).is_empty(), "nobody else works there");
    assert_eq!(
        notes(&model, TESTS).len(),
        1,
        "nor is it news to a turn that ended"
    );
    finish(&mut model, REDIS);

    // What one handed work to works for it, though it rests itself.
    send(&mut model, LOGIN);
    let name = SharedString::from("Scout");
    let news = News::Began;
    tell(&mut model, LOGIN, vec![Event::Subagent { name, news }]);
    finish(&mut model, LOGIN);
    send(&mut model, TESTS);
    assert!(notes(&model, TESTS)[0].contains("Fix login"));

    // A folder in that folder is a part of it.
    let project = model.projects.iter_mut().find(|of| of.id == ProjectId(3));
    project.unwrap().folder = "/nowhere/harbor/notes".into();
    send(&mut model, NOTES);
    assert!(notes(&model, NOTES)[0].starts_with("2 other threads"));
}

/// The app as it is opened again.
fn again(model: &Model) -> Model {
    let work = serde_json::to_string(&model.work(5_000)).unwrap();
    let mut again = Model::new(
        Settings::default(),
        &serde_json::from_str(&work).unwrap(),
        1_000_000,
        None,
    );
    again.threads.retain(|_, thread| !thread.archived);
    again
}

#[test]
fn the_last_turn_is_there_again_and_one_that_was_cut_ends_then() {
    let mut model = after_a_turn(NOTES);
    let note = send(&mut model, TESTS).pop();
    let Some(Effect::NoteTurn(note)) = note else {
        panic!("it began");
    };
    is_noted(&mut model, &note, Ok("c"));
    // Of one that was not noted yet, nothing is kept.
    send(&mut model, REDIS);

    let mut model = again(&model);
    assert_eq!(places(&model).len(), 2);
    assert_eq!(trees(&model, NOTES), ("a".into(), Some("b".into())));
    assert_eq!(told(&model, NOTES).unwrap().began, 5_000 - 1_000_000);
    let why = status(&model, REDIS).unwrap().unwrap_err();
    assert!(why.contains("from the next one on"), "{why}");

    let read = ModelMessage::Windows(WindowMessage::Focused(WindowId::MAIN));
    let end = one_note(asks(&mut model, read));
    assert_eq!((end.thread, &end.place), (TESTS, &note.place));
    is_noted(&mut model, &end, Ok("d"));
    assert_eq!(trees(&model, TESTS), ("c".into(), Some("d".into())));
    let notes = told(&model, TESTS).unwrap().notes;
    assert!(notes[0].starts_with("618code closed before"));

    // The system's clock is set right: it was as long ago as that says.
    update(&mut model, 0, ModelMessage::ClockSet(60_000));
    let of = told(&model, NOTES).unwrap();
    let before = 5_000 - 1_000_000 - 60_000;
    assert_eq!((of.began, of.ended), (before, Some(before)));
}

#[test]
fn what_is_not_known_is_said_and_what_nobody_needs_goes() {
    let mut model = world();
    let note = one_note(send(&mut model, NOTES));
    let gone = is_noted(&mut model, &note, Err("It is in no repository."));
    assert_eq!(gone, [Effect::ForgetTurn(note.place)]);
    let why = "There is no telling what this turn changed. It is in no repository.";
    let says = |model: &Model| status(model, NOTES).unwrap().unwrap_err();
    assert_eq!(says(&model), why);
    assert_eq!(finish(&mut model, NOTES), [], "nor how it ends then");
    assert_eq!(says(&model), why);

    let mut model = after_a_turn(NOTES);
    let place = places(&model);
    let archived = ModelMessage::Threads(ThreadMessage::Archived(NOTES));
    let gone = asks(&mut model, archived);
    assert!(
        gone.iter()
            .any(|of| matches!(of, Effect::ForgetTurn(gone) if place.contains(gone)))
    );
    assert!(!places(&model).contains(&place[place.len() - 1]));

    // Back again, also after a run of the app, it says where that went.
    let back = ModelMessage::Aside(AsideMessage::BroughtBack(NOTES));
    asks(&mut model, back);
    let mut model = again(&model);
    assert!(says(&model).starts_with("Archiving this thread removed"));
    let note = one_note(send(&mut model, NOTES));
    is_noted(&mut model, &note, Err("It is in no repository."));
    assert_eq!(says(&model), why);
}

#[test]
fn a_turn_is_looked_up_while_it_is_in_sight_and_once_it_ended_only_once() {
    let mut model = world();
    let window =
        |message: fn(WindowId) -> WindowMessage| ModelMessage::Windows(message(WindowId::MAIN));
    // The running thread that is in front was noted as the world began.
    update(
        &mut model,
        0,
        window(|of| WindowMessage::SidebarToggled(of, Region::Folder)),
    );
    update(
        &mut model,
        0,
        window(|of| WindowMessage::SinceChosen(of, Since::Turn)),
    );
    let turns = |model: &Model| wanted(model, HARBOR).unwrap().turns;
    assert_eq!(turns(&model), [], "the page of files is in front");
    update(
        &mut model,
        0,
        window(|of| WindowMessage::PageChosen(of, Page::Git)),
    );
    assert_eq!(turns(&model), [], "how it began is not noted yet");
    finish(&mut model, LOGIN);
    let Some(Effect::NoteTurn(note)) = send(&mut model, LOGIN).pop() else {
        panic!("it began");
    };
    is_noted(&mut model, &note, Ok("a"));
    let wanted_now = turns(&model);
    assert!(wanted_now.len() == 1 && wanted_now[0].status);

    let found = |model: &mut Model, noted: Noted, names: &[&'static str]| {
        let files = names.iter().map(|&path| Changed {
            path: path.into(),
            was: None,
            what: What::Added,
            lines: None,
        });
        let status = Status {
            branch: SharedString::default(),
            files: files.collect(),
        };
        let found = crate::files::Found {
            folder: model.project(HARBOR).unwrap().folder.clone(),
            turns: vec![(LOGIN, noted, Ok(status))],
            ..Default::default()
        };
        let found = ModelMessage::Folders(FolderMessage::Found(HARBOR, found));
        update(model, 0, found).reach
    };
    let files = |model: &Model| status(model, LOGIN).unwrap().unwrap().files.len();
    let running = wanted_now[0].noted.clone().unwrap();
    assert_eq!(found(&mut model, running.clone(), &["a"]), Reach::Model);
    assert_eq!(found(&mut model, running.clone(), &["a"]), Reach::Nothing);
    let end = one_note(finish(&mut model, LOGIN));
    is_noted(&mut model, &end, Ok("b"));
    // A look of before it ended is too late.
    assert_eq!(found(&mut model, running, &["a", "b", "c"]), Reach::Nothing);
    assert_eq!(files(&model), 1);
    let ended = turns(&model)[0].noted.clone().unwrap();
    assert_eq!(ended.ended.as_deref(), Some("b"));
    assert_eq!(found(&mut model, ended, &["a", "b"]), Reach::Model);
    assert_eq!(files(&model), 2);
    assert_eq!(turns(&model), []);
}

#[test]
fn how_a_turn_ended_is_not_made_up_after_a_restart() {
    // What came of the note of its end.
    for (noted, says) in [(Some("Too much to copy."), "Too much to copy."), (None, "")] {
        let mut model = world();
        let note = one_note(send(&mut model, NOTES));
        is_noted(&mut model, &note, Ok("a"));
        let end = one_note(finish(&mut model, NOTES));
        let ended = told(&model, NOTES).unwrap().ended.unwrap();
        if let Some(why) = noted {
            is_noted(&mut model, &end, Err(why));
        }
        let mut model = again(&model);
        let read = ModelMessage::Windows(WindowMessage::Focused(WindowId::MAIN));
        let effects = update(&mut model, 9_000, read).effects;
        let notes = effects
            .iter()
            .filter(|of| matches!(of, Effect::NoteTurn(_)));
        // It is told when it ended, not when the app was opened.
        let told = told(&model, NOTES).unwrap();
        assert_eq!(told.ended, Some(ended + 5_000 - 1_000_000));
        if noted.is_some() {
            assert_eq!(notes.count(), 0);
            let why = status(&model, NOTES).unwrap().unwrap_err();
            assert!(why.contains(says) && told.notes.is_empty(), "{why}");
        } else {
            assert_eq!(notes.count(), 1);
            assert!(told.notes[0].starts_with("618code closed before it noted"));
        }
    }
}

#[test]
fn a_thread_that_worked_between_an_end_and_the_waking_is_told_of() {
    let noted = |model: &mut Model, effects: Vec<Effect>| {
        for effect in effects {
            if let Effect::NoteTurn(note) = effect {
                is_noted(model, &note, Ok("a"));
            }
        }
    };
    let send_noted = |model: &mut Model, thread| {
        let effects = send(model, thread);
        noted(model, effects);
    };
    let finish_noted = |model: &mut Model, thread| {
        let effects = finish(model, thread);
        noted(model, effects);
    };
    let mut model = crate::testing::world();
    finish(&mut model, ThreadId(4));
    finish(&mut model, LOGIN);
    send_noted(&mut model, LOGIN);
    finish_noted(&mut model, LOGIN);
    send(&mut model, TESTS);
    let notes = |model: &Model| told(model, LOGIN).unwrap().notes;
    assert!(notes(&model).is_empty(), "it had ended");
    finish(&mut model, TESTS);
    tell(&mut model, LOGIN, vec![Event::Woke]);
    assert!(
        notes(&model)[0].contains("Flaky checkout test"),
        "{:?}",
        notes(&model)
    );

    // Also one that was at work as it ended, though it rests by now.
    send(&mut model, REDIS);
    finish_noted(&mut model, LOGIN);
    finish(&mut model, REDIS);
    tell(&mut model, LOGIN, vec![Event::Woke]);
    assert_eq!(notes(&model).len(), 1);
    assert!(
        notes(&model)[0].contains("Move sessions"),
        "{:?}",
        notes(&model)
    );
    // One the user begins has nothing of that.
    finish_noted(&mut model, LOGIN);
    send_noted(&mut model, LOGIN);
    assert!(notes(&model).is_empty());
}

#[test]
fn a_turn_that_ends_at_once_is_noted_after_its_beginning_was() {
    let mut model = world();
    let first = one_note(send(&mut model, NOTES));
    assert_eq!(finish(&mut model, NOTES), []);
    let end = one_note(is_noted(&mut model, &first, Ok("a")));
    assert_eq!(end.before.as_deref(), Some("a"));
    is_noted(&mut model, &end, Ok("b"));
    assert_eq!(trees(&model, NOTES), ("a".into(), Some("b".into())));
}

#[test]
fn an_agent_that_wakes_before_anything_was_noted_begins_anew() {
    let mut model = world();
    let first = one_note(send(&mut model, NOTES));
    assert_eq!(finish(&mut model, NOTES), []);
    let effects = tell(&mut model, NOTES, vec![Event::Woke]);
    let [Effect::ForgetTurn(gone), Effect::NoteTurn(note)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(*gone == first.place && note.before.is_none());
    let late = is_noted(&mut model, &first, Ok("a"));
    assert_eq!(late, [Effect::ForgetTurn(first.place)]);
    is_noted(&mut model, note, Ok("b"));
    let end = one_note(finish(&mut model, NOTES));
    is_noted(&mut model, &end, Ok("c"));
    assert_eq!(trees(&model, NOTES), ("b".into(), Some("c".into())));
}

#[test]
fn a_message_that_was_refused_leaves_the_last_turn_as_it_was() {
    let mut model = after_a_turn(NOTES);
    let limits = Limits {
        warn: None,
        stop: Some(1.0),
    };
    model.desk_mut(NOTES).unwrap().setup.limits = limits;
    let before = (trees(&model, NOTES), places(&model));
    let note = one_note(send(&mut model, NOTES));
    let refused = vec![Event::NotTaken, Event::LimitReached { spent: None }];
    assert_eq!(
        tell(&mut model, NOTES, refused),
        [Effect::ForgetTurn(note.place)]
    );
    assert_eq!((trees(&model, NOTES), places(&model)), before);

    // One that is taken takes its place once it ended.
    let raised = ThreadMessage::LimitsChosen(
        NOTES,
        Limits {
            stop: Some(2.0),
            ..limits
        },
    );
    let note = one_note(asks(&mut model, ModelMessage::Threads(raised)));
    is_noted(&mut model, &note, Ok("c"));
    let effects = finish(&mut model, NOTES);
    let [Effect::ForgetTurn(gone), Effect::NoteTurn(ended)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(before.1.contains(gone) && ended.place == note.place);
}

#[test]
fn the_turn_after_one_that_was_taken_back_in_a_terminal_is_noted_as_another() {
    let mut model = crate::testing::world();
    let named = Event::SessionNamed("s-1".into());
    tell(&mut model, TESTS, vec![named, Event::Rests]);
    let begun = model.threads[&TESTS].turns_begun;
    send(&mut model, TESTS);
    one_note(tell(&mut model, TESTS, vec![Event::Abreast]));
    finish(&mut model, TESTS);
    // It goes on from the message before there, and has as many turns again.
    tell(&mut model, TESTS, vec![Event::Rests]);
    send(&mut model, TESTS);
    let turn = |at| {
        let end = Event::TurnEnded(TurnOutcome::Finished);
        let text = "One".into();
        [Past::Prompt { at, text }, Past::Event { at, event: end }]
    };
    let past = (0..i64::from(begun)).flat_map(turn).collect();
    tell(&mut model, TESTS, vec![Event::Changed]);
    let told = vec![Event::Abreast, Event::Remembered(Ok(past))];
    assert_eq!(notes(&tell(&mut model, TESTS, told)), 1);
}

fn notes(effects: &[Effect]) -> usize {
    let is = |of: &&Effect| matches!(of, Effect::NoteTurn(_));
    effects.iter().filter(is).count()
}
