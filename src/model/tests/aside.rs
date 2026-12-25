//! Threads that are out of the way: who leaves them out, and each way back.

use super::*;
use crate::model::aside::{self, Aside, Message as AsideMessage, Shelf};
use crate::model::chrome::{self, Group};
use crate::model::subagents;

const HOUR: Millis = 60 * 60_000;

fn put(model: &mut Model, message: AsideMessage) -> Outcome {
    update(model, 1_000, Message::Aside(message))
}

fn settled(id: ThreadId) -> Model {
    let mut model = model();
    put(&mut model, AsideMessage::Settled(id));
    assert!(!is_listed(&model, id));
    model
}

fn snoozed(id: ThreadId, until: Millis) -> Model {
    let mut model = model();
    put(&mut model, AsideMessage::Snoozed(id, until));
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
    put(&mut model, AsideMessage::Settled(RESTING));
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
    let model = snoozed(LOGIN, 2 * HOUR);
    let next = next_run(&model, HOUR);
    assert!(!is_listed(&next, LOGIN));
    assert!(aside::is_due(&next, 2 * HOUR));
    // The time passed while the app was closed.
    assert!(is_listed(&next_run(&model, 2 * HOUR), LOGIN));

    let mut settled = settled(LOGIN);
    report(&mut settled, LOGIN, [Event::SessionNamed("s-1".into())]);
    let mut next = next_run(&settled, 100 * HOUR);
    assert_eq!(aside::shelf_of(&next, LOGIN), Some(Shelf::Settled));
    assert_eq!(aside::since(&next, LOGIN), 1_000 - 100 * HOUR);
    // Nor is what was said before news, as it is read.
    windows(&mut next, WindowMessage::Show(MAIN, tab(LOGIN)));
    threads(&mut next, ThreadMessage::Shown(LOGIN));
    let past = [approval(1), failed()].map(|event| Past::Event { at: -5, event });
    report(&mut next, LOGIN, [Event::Remembered(Ok(past.into()))]);
    assert!(!is_listed(&next, LOGIN));
}

#[test]
fn its_tabs_close_and_those_of_its_subagents() {
    let mut model = model();
    let news = crate::agent::News::Began;
    let name = "Scout".into();
    report(&mut model, LOGIN, [Event::Subagent { name, news }]);
    let scout = subagents::of(&model, LOGIN)[0];
    windows(&mut model, WindowMessage::Show(MAIN, tab(scout)));
    put(&mut model, AsideMessage::Settled(LOGIN));
    assert_eq!(layout(&model, MAIN), "h(t(thread-2,agents*))");
    // It is a part of the thread: it goes nowhere by itself, nor is what it
    // does news of the thread.
    put(&mut model, AsideMessage::Settled(scout));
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
    let sent = say(&mut model, LOGIN, "Go on");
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
    put(&mut model, AsideMessage::Snoozed(RESTING, 2 * HOUR));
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
