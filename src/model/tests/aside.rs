//! Threads that are out of the way: who leaves them out, and each way back.

use super::*;
use crate::model::aside::{self, Aside, Message as AsideMessage, Shelf};
use crate::model::chrome::{self, Group};
use crate::model::last_turn::{self, Message as TurnMessage, Note};
use crate::model::search::Message as SearchMessage;
use crate::model::side_questions;
use crate::model::subagents;
use crate::search::Hit;

const HOUR: Millis = 60 * 60_000;
/// At rest, with a thread at work in its folder.
const NOTES: ThreadId = ThreadId(12);

fn put(model: &mut Model, message: AsideMessage) -> Outcome {
    update(model, 1_000, Message::Aside(message))
}

/// The user puts it away as it is now.
pub(super) fn settle(model: &mut Model, id: ThreadId) -> Outcome {
    let seen = aside::seen(model, id);
    put(model, AsideMessage::Settled(id, seen))
}

pub(super) fn snooze(model: &mut Model, id: ThreadId, until: Millis) -> Outcome {
    let seen = aside::seen(model, id);
    put(model, AsideMessage::Snoozed(id, until, seen))
}

fn settled(id: ThreadId) -> Model {
    let mut model = model();
    settle(&mut model, id);
    assert!(!is_listed(&model, id));
    model
}

fn snoozed(id: ThreadId, until: Millis) -> Model {
    let mut model = model();
    snooze(&mut model, id, until);
    assert!(!is_listed(&model, id));
    model
}

/// Whether the thread is in the sidebar, and the same in all that is to agree
/// with it.
fn is_listed(model: &Model, id: ThreadId) -> bool {
    let sections = chrome::sections(model, MAIN);
    let in_sidebar = sections.iter().any(|of| of.threads.contains(&id));
    let groups = Group::ALL.map(|of| chrome::group(model, of));
    let in_agents = groups.iter().any(|threads| threads.contains(&id));
    assert_eq!(in_sidebar, in_agents, "the Agents tab");
    let at_work = chrome::at_work(model, None);
    let works = model.threads[&id].status.in_turn();
    assert_eq!(at_work.contains(&id), in_sidebar && works, "the bottom bar");
    let counts = select::counts(model);
    assert_eq!(counts.running + counts.waiting, at_work.len());
    assert_eq!(aside::recent(model).any(|of| of == id), in_sidebar);
    let on = |shelf: &Shelf| aside::shelved(model, MAIN, *shelf).count;
    assert_eq!(Shelf::ALL.iter().map(on).sum::<usize>() == 0, in_sidebar);
    in_sidebar
}

/// The app as the next run finds it at `epoch`, this one begun at 0.
fn next_run(model: &Model, epoch: Millis) -> Model {
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work: Work = serde_json::from_str(&kept).unwrap();
    Model::new(Settings::default(), &work, epoch, None)
}

fn failed() -> Event {
    Event::TurnEnded(TurnOutcome::Failed("No.".into()))
}

#[test]
fn a_settled_thread_is_out_of_the_way_until_something_new_happens() {
    // It works on, and that alone is no news.
    let mut model = settled(LOGIN);
    let doing = Event::Doing("Looking".into());
    report(&mut model, LOGIN, [doing, Event::TextChunk("Hm.".into())]);
    assert!(!is_listed(&model, LOGIN));
    let ended = report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert!(is_listed(&model, LOGIN) && ended.effects.contains(&Effect::SaveWork));

    for event in [approval(9_000), failed()] {
        let mut model = settled(LOGIN);
        report(&mut model, LOGIN, [event]);
        assert!(is_listed(&model, LOGIN));
    }
    let mut model = settled(RESTING);
    report(&mut model, RESTING, [Event::Woke]);
    assert!(is_listed(&model, RESTING));

    // To read in it is not to take it back, but to write in it is.
    let mut model = settled(RESTING);
    windows(&mut model, WindowMessage::Show(MAIN, tab(RESTING)));
    assert!(!is_listed(&model, RESTING));
    say(&mut model, RESTING, "One more thing");
    assert!(is_listed(&model, RESTING));

    let mut model = settled(RESTING);
    put(&mut model, AsideMessage::BroughtBack(RESTING));
    assert!(is_listed(&model, RESTING));
}

#[test]
fn a_snoozed_thread_is_back_early_only_if_it_needs_the_user_or_fails() {
    let mut model = snoozed(LOGIN, HOUR);
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    report(&mut model, LOGIN, [Event::Woke]);
    assert!(!is_listed(&model, LOGIN));
    report(&mut model, LOGIN, [approval(9_000)]);
    assert!(is_listed(&model, LOGIN));

    let mut model = snoozed(LOGIN, HOUR);
    report(&mut model, LOGIN, [failed()]);
    assert!(is_listed(&model, LOGIN));

    // What it asked already as it was snoozed can wait, until it is answered.
    let mut model = snoozed(OPUS, HOUR);
    let asked = model.threads[&OPUS].awaited().unwrap();
    let entry = model.threads[&OPUS].conversation.get(asked).unwrap();
    let EntryKind::Approval { asked, .. } = &entry.kind else {
        panic!("it asks to run something");
    };
    let decided = ThreadMessage::Decided {
        thread: OPUS,
        request: asked.request,
        decision: Decision::AllowOnce,
    };
    threads(&mut model, decided);
    assert!(is_listed(&model, OPUS));
}

#[test]
fn a_snooze_ends_by_the_systems_clock() {
    let mut model = snoozed(LOGIN, HOUR);
    settle(&mut model, RESTING);
    assert!(!aside::is_due(&model, HOUR - 1));
    // The computer slept: the app's own time went on by a second.
    assert!(aside::is_due(&model, HOUR));
    let due = put(&mut model, AsideMessage::Due(HOUR));
    assert_eq!(due.effects[0], Effect::SaveWork);
    assert_eq!(model.threads[&LOGIN].aside, None);
    assert_eq!(model.threads[&RESTING].aside, Some(Aside::Settled));
    assert!(!aside::is_due(&model, 9 * HOUR));
}

#[test]
fn what_is_out_of_the_way_is_so_in_the_next_run() {
    let model = snoozed(RESTING, 2 * HOUR);
    let next = next_run(&model, HOUR);
    assert!(!is_listed(&next, RESTING));
    assert!(aside::is_due(&next, 2 * HOUR));
    // The time passed while the app was closed.
    assert!(is_listed(&next_run(&model, 2 * HOUR), RESTING));

    let mut settled = settled(RESTING);
    report(&mut settled, RESTING, [Event::SessionNamed("s-1".into())]);
    let mut next = next_run(&settled, 100 * HOUR);
    assert_eq!(aside::shelf_of(&next, RESTING), Some(Shelf::Settled));
    assert_eq!(aside::since(&next, RESTING), 1_000 - 100 * HOUR);
    // Nor is what was said before news, as it is read.
    windows(&mut next, WindowMessage::Show(MAIN, tab(RESTING)));
    threads(&mut next, ThreadMessage::Shown(RESTING));
    let past = [approval(1), failed()].map(|event| Past::Event { at: -5, event });
    report(&mut next, RESTING, [Event::Remembered(Ok(past.into()))]);
    assert!(!is_listed(&next, RESTING));
}

#[test]
fn its_tabs_close_and_those_of_its_subagents() {
    let mut model = model();
    let news = crate::agent::News::Began;
    let name = "Scout".into();
    report(&mut model, LOGIN, [Event::Subagent { name, news }]);
    let scout = subagents::of(&model, LOGIN)[0];
    windows(&mut model, WindowMessage::Show(MAIN, tab(scout)));
    settle(&mut model, LOGIN);
    assert_eq!(layout(&model, MAIN), "h(t(thread-2,agents*))");
    // It is a part of the thread: it goes nowhere by itself, nor is what it
    // does news of the thread.
    settle(&mut model, scout);
    assert_eq!(model.threads[&scout].aside, None);
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    let news = crate::agent::News::Did(Box::new(ended));
    let name = "Scout".into();
    report(&mut model, LOGIN, [Event::Subagent { name, news }]);
    assert!(!is_listed(&model, LOGIN));
}

#[test]
fn an_archived_thread_is_restored_with_its_conversation() {
    let mut model = settled(LOGIN);
    report(&mut model, LOGIN, [Event::SessionNamed("s-1".into())]);
    let said = model.threads[&LOGIN].conversation.len();
    threads(&mut model, ThreadMessage::Archived(LOGIN));
    assert_eq!(aside::shelf_of(&model, LOGIN), Some(Shelf::Archived));
    let restored = put(&mut model, AsideMessage::BroughtBack(LOGIN));
    assert_eq!(restored.effects[0], Effect::SaveWork);
    assert!(is_listed(&model, LOGIN));
    assert!(model.threads[&LOGIN].conversation.len() >= said);
    // Another program may have gone on with it meanwhile.
    say(&mut model, LOGIN, "Go on");
    let sent = report(&mut model, LOGIN, [Event::Abreast]);
    let [Command::Prompt { setup, .. }] = orders(&sent)[..] else {
        panic!("{:?}", sent.effects);
    };
    assert_eq!(setup.session.as_ref().map(|id| id.as_str()), Some("s-1"));

    // In a later run its agent is asked for it, though it was asked already
    // as the thread was archived.
    threads(&mut model, ThreadMessage::Archived(LOGIN));
    let mut next = next_run(&model, HOUR);
    put(&mut next, AsideMessage::BroughtBack(LOGIN));
    threads(&mut next, ThreadMessage::Shown(LOGIN));
    threads(&mut next, ThreadMessage::Archived(LOGIN));
    put(&mut next, AsideMessage::BroughtBack(LOGIN));
    assert!(is_listed(&next, LOGIN));
    let shown = threads(&mut next, ThreadMessage::Shown(LOGIN));
    assert!(matches!(orders(&shown)[..], [Command::Remember(_)]));
}

#[test]
fn a_shelf_has_the_next_to_be_back_first_and_a_search_looks_into_it() {
    let mut model = snoozed(LOGIN, 3 * HOUR);
    snooze(&mut model, RESTING, 2 * HOUR);
    let on = |model: &Model| aside::shelved(model, MAIN, Shelf::Snoozed);
    let folded = on(&model);
    assert!(folded.folded && folded.count == 2 && folded.threads.is_empty());
    put(&mut model, AsideMessage::ShelfPressed(Shelf::Snoozed));
    assert_eq!(on(&model).threads, [RESTING, LOGIN]);
    put(&mut model, AsideMessage::ShelfPressed(Shelf::Snoozed));

    let typed = chrome::Message::SearchChanged(MAIN, "login".to_owned());
    update(&mut model, 0, Message::Chrome(typed));
    assert_eq!(on(&model).threads, [LOGIN]);
    assert_eq!(chrome::found(&model, MAIN), [LOGIN]);
}

#[test]
fn a_picked_time_of_day_stays_that_as_the_clock_is_set() {
    let mut model = snoozed(LOGIN, 8 * HOUR);
    model.threads.get_mut(&LOGIN).unwrap().aside_at = -2 * HOUR;
    for (by, since) in [(HOUR, -3 * HOUR), (-2 * HOUR, -HOUR)] {
        update(&mut model, 0, Message::ClockSet(by));
        assert_eq!(aside::snoozed_until(&model, LOGIN), Some(8 * HOUR));
        assert_eq!(aside::since(&model, LOGIN), since);
    }
}

#[test]
fn a_draft_is_marked_while_nobody_has_it_in_front() {
    let mut model = model();
    let drafted = |model: &Model| select::is_drafted(model, LOGIN);
    let typed = |text: &str| ThreadMessage::DraftChanged(LOGIN, text.into());
    threads(&mut model, typed("Half a"));
    assert!(!drafted(&model));
    // It is still in front as another app has the keyboard.
    windows(&mut model, WindowMessage::Blurred(MAIN));
    assert!(!drafted(&model));
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    assert!(drafted(&model));
    threads(&mut model, typed("  \n"));
    assert!(!drafted(&model));
    let files = ThreadMessage::Attached(LOGIN, vec!["/tmp/a.png".into()]);
    threads(&mut model, files);
    assert!(drafted(&model));
}

fn notes(outcome: &Outcome) -> Vec<Note> {
    let of = |effect: &Effect| match effect {
        Effect::NoteTurn(note) => Some(note.clone()),
        _ => None,
    };
    outcome.effects.iter().filter_map(of).collect()
}

/// It is told how the folder was.
fn noted(model: &mut Model, note: &Note, tree: &'static str) {
    let noted = TurnMessage::Noted {
        thread: note.thread,
        number: note.number,
        place: note.place.clone(),
        noted: Ok(tree.into()),
    };
    update(model, 1_500, Message::LastTurn(noted));
}

/// A turn of [`NOTES`] begins, and is noted.
fn begin(model: &mut Model) {
    let sent = say(model, NOTES, "Go on");
    let note = notes(&sent).pop().expect("how it began is noted");
    noted(model, &note, "a");
}

#[test]
fn the_turns_of_a_thread_out_of_the_way_are_noted_as_they_go() {
    let finished = || [Event::TurnEnded(TurnOutcome::Finished)];
    let mut model = model();
    snooze(&mut model, NOTES, HOUR);
    let woke = report(&mut model, NOTES, [Event::Woke]);
    assert_eq!(notes(&woke).len(), 1);
    // Its writer brought it back by the next one.
    report(&mut model, NOTES, finished());
    begin(&mut model);
    snooze(&mut model, NOTES, HOUR);
    let ended = report(&mut model, NOTES, finished());
    assert_eq!(notes(&ended).len(), 1);
    assert!(!last_turn::goes_on(&model, NOTES));
    // What changes in the folder until it is back is not of the turn.
    let due = put(&mut model, AsideMessage::Due(HOUR));
    assert!(notes(&due).is_empty());
}

#[test]
fn a_settled_thread_at_work_is_named_beside_another_ones_turn() {
    let mut model = model();
    model.threads.get_mut(&LOGIN).unwrap().desk.project = model.threads[&NOTES].desk.project;
    threads(&mut model, ThreadMessage::Archived(ThreadId(9)));
    settle(&mut model, LOGIN);
    begin(&mut model);
    let told = last_turn::told(&model, NOTES).unwrap();
    assert!(told.notes[0].contains("\u{201c}Fix login\u{201d} worked in this folder"));
}

/// [`NOTES`] with a message that waits for its subagent.
fn with_one_that_waits() -> Model {
    let mut model = model();
    say(&mut model, NOTES, "Go on");
    let news = crate::agent::News::Began;
    let name = "Scout".into();
    let handed = Event::Subagent { name, news };
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    let named = Event::SessionNamed("s-1".into());
    report(&mut model, NOTES, [named, handed, ended]);
    let full = crate::agent::Permission::Full;
    threads(&mut model, ThreadMessage::PermissionChosen(NOTES, full));
    say(&mut model, NOTES, "Then this");
    assert_eq!(model.threads[&NOTES].queue.len(), 1);
    model
}

#[test]
fn what_waits_to_be_sent_is_in_the_message_box_of_a_restored_thread() {
    let mut model = with_one_that_waits();
    threads(&mut model, ThreadMessage::Archived(NOTES));
    // The wait that began before that ends.
    let sent = threads(&mut model, ThreadMessage::GoOn(NOTES));
    assert!(orders(&sent).is_empty());
    let mut next = next_run(&model, HOUR);
    for model in [&mut model, &mut next] {
        put(model, AsideMessage::BroughtBack(NOTES));
        let thread = &model.threads[&NOTES];
        assert_eq!(thread.desk.draft.text, "Then this");
        assert!(thread.queue.is_empty());
    }
}

#[test]
fn an_archived_thread_begins_no_turn() {
    let mut model = with_one_that_waits();
    // However something came to wait in it.
    model.threads.get_mut(&NOTES).unwrap().archived = true;
    let scout = subagents::of(&model, NOTES)[0];
    model.threads.remove(&scout);
    let sent = threads(&mut model, ThreadMessage::GoOn(NOTES));
    assert!(orders(&sent).is_empty());
}

#[test]
fn one_that_needs_the_user_since_the_menu_opened_is_not_put_away() {
    for event in [approval(9_000), failed()] {
        let mut model = model();
        let seen = aside::seen(&model, LOGIN);
        put(&mut model, AsideMessage::Picking(MAIN, LOGIN, seen));
        assert!(!aside::stays(&model, LOGIN, seen));
        report(&mut model, LOGIN, [event]);
        assert!(aside::stays(&model, LOGIN, seen));
        put(&mut model, AsideMessage::Snoozed(LOGIN, HOUR, seen));
        put(&mut model, AsideMessage::Settled(LOGIN, seen));
        assert!(is_listed(&model, LOGIN));
        // The panel is there still, to say so.
        assert_eq!(aside::picking(&model, MAIN), Some((LOGIN, seen)));
        // Seen, it is as the user wants it.
        settle(&mut model, LOGIN);
        assert!(!is_listed(&model, LOGIN));
    }
}

#[test]
fn a_folded_shelf_counts_who_waits_as_a_folded_project_does() {
    let mut model = settled(OPUS);
    settle(&mut model, RESTING);
    let on = |model: &Model| aside::shelved(model, MAIN, Shelf::Settled);
    assert_eq!((on(&model).count, on(&model).waiting), (2, 1));
    put(&mut model, AsideMessage::ShelfPressed(Shelf::Settled));
    assert_eq!(on(&model).waiting, 0);
}

#[test]
fn a_turn_that_the_end_of_the_app_cut_brings_its_thread_back() {
    assert!(is_listed(&next_run(&settled(LOGIN), HOUR), LOGIN));
    assert!(is_listed(&next_run(&snoozed(LOGIN, 9 * HOUR), HOUR), LOGIN));
}

#[test]
fn a_save_with_something_of_a_later_version_has_its_threads() {
    let model = snoozed(RESTING, HOUR);
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    for later in [r#""muted""#, r#"{"muted":{"until":5}}"#, "7"] {
        let kept = kept.replace(r#"{"snoozed":3600000}"#, later);
        let work: Work = serde_json::from_str(&kept).unwrap();
        let next = Model::new(Settings::default(), &work, 0, None);
        assert_eq!(next.threads[&RESTING].aside, None);
    }
}

#[test]
fn a_message_found_in_one_that_is_settled_is_read_where_it_is() {
    for is_archived in [false, true] {
        let mut model = settled(RESTING);
        if is_archived {
            threads(&mut model, ThreadMessage::Archived(RESTING));
        }
        let hit = Hit {
            thread: RESTING,
            number: 0,
            at: 5,
            users: false,
            line: "The pole".into(),
            mark: 4..8,
            words: "pole".into(),
            text: "The pole".into(),
        };
        let opened = SearchMessage::Opened(MAIN, hit);
        update(&mut model, 0, Message::Search(opened));
        assert_eq!(select::focused(&model, MAIN), Some(tab(RESTING)));
        assert_eq!(is_listed(&model, RESTING), is_archived);
    }
}

#[test]
fn the_tab_of_the_questions_about_it_closes_too() {
    let mut model = model();
    threads(&mut model, ThreadMessage::AskOnSide(NOTES));
    let side = side_questions::of(&model, NOTES).unwrap();
    assert!(model.windows.window_of(Kind::Thread(side)).is_some());
    settle(&mut model, NOTES);
    assert!(model.windows.window_of(Kind::Thread(side)).is_none());
}
