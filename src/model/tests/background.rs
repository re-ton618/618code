//! The app without a window, and what keeps the computer awake.

use super::*;
use crate::agent::News as SubagentNews;
use crate::model::background::{
    Asks, Choice, Message as BackgroundMessage, asks, at_work, keeps_awake, windows as open_windows,
};
use crate::model::settings::{Message as SettingsMessage, WhenClosed};
use crate::model::terminals::{self, Message as TerminalMessage, TerminalId};
use crate::model::voice::{Message as VoiceMessage, News, Order, Stage, stage};

fn send(model: &mut Model, message: BackgroundMessage) -> Vec<Effect> {
    update(model, 1_000, Message::Background(message)).effects
}

fn settle(model: &mut Model, thread: ThreadId) {
    report(model, thread, [Event::TurnEnded(TurnOutcome::Finished)]);
}

#[test]
fn what_finishes_without_a_window_is_news_until_one_is_back() {
    let mut model = model();
    send(&mut model, BackgroundMessage::Closing);
    assert!(open_windows(&model).is_empty());
    settle(&mut model, LOGIN);
    // Its tab is in front of the window that is gone.
    assert_eq!(model.threads[&LOGIN].status, Status::Done);
    // What wants a window in front has them back.
    windows(&mut model, WindowMessage::Show(MAIN, tab(OPUS)));
    assert_eq!(open_windows(&model), [MAIN]);
    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    windows(&mut model, WindowMessage::Focused(MAIN));
    assert_eq!(model.threads[&LOGIN].status, Status::Idle);
}

#[test]
fn a_new_thread_from_the_tray_brings_the_window_with_it() {
    let mut model = model();
    send(&mut model, BackgroundMessage::Closing);
    let count = model.threads.len();
    let effects = send(&mut model, BackgroundMessage::NewThread);
    assert_eq!(model.threads.len(), count + 1);
    assert_eq!(open_windows(&model), [MAIN]);
    assert!(matches!(effects.last(), Some(Effect::FocusComposer(_))));
}

#[test]
fn nothing_listens_nor_is_looked_at_where_nobody_sees_it() {
    let mut model = model();
    let press = Message::Voice(VoiceMessage::Pressed(LOGIN));
    let began = update(&mut model, 0, press).effects;
    let number = began.iter().find_map(|effect| match effect {
        Effect::Voice(Order::Start(number, _)) => Some(*number),
        _ => None,
    });
    let number = number.unwrap();
    let open = VoiceMessage::Heard(vec![(number, News::Recording)]);
    update(&mut model, 0, Message::Voice(open));
    update(
        &mut model,
        0,
        Message::Terminals(TerminalMessage::Wanted(MAIN)),
    );
    assert_eq!(terminals::shown(&model, MAIN), Some(TerminalId(0)));
    windows(
        &mut model,
        WindowMessage::SidebarToggled(MAIN, Region::Folder),
    );
    let project = model.desk(LOGIN).unwrap().project;
    let looks = |model: &Model| !folders::wanted(model, project).unwrap().list.is_empty();
    assert!(looks(&model));

    let effects = send(&mut model, BackgroundMessage::Closing);
    // What was said is written down, not lost.
    assert!(effects.contains(&Effect::Voice(Order::Stop(number))));
    assert_eq!(stage(&model, LOGIN), Some(Stage::Finishing));
    assert_eq!(terminals::shown(&model, MAIN), None);
    assert_eq!(terminals::all(&model), [TerminalId(0)]);
    assert!(!looks(&model));
    send(&mut model, BackgroundMessage::Opening);
    assert!(looks(&model));
}

#[test]
fn quitting_counts_a_thread_once_whoever_works_in_it() {
    let mut model = model();
    // Three run, and two wait for the user in the middle of a turn.
    assert_eq!(at_work(&model), 5);
    let news = SubagentNews::Began;
    let name = "Reader".into();
    report(&mut model, LOGIN, [Event::Subagent { name, news }]);
    assert_eq!(at_work(&model), 5);
    // Its own turn is over, and the one it handed work to goes on.
    settle(&mut model, LOGIN);
    assert_eq!(at_work(&model), 5);
    assert_eq!(select::counts(&model).running, 2);

    let effects = send(&mut model, BackgroundMessage::Quitting(Some(MAIN)));
    assert_eq!(effects, []);
    assert_eq!(asks(&model, MAIN), Some(Asks::Quitting));
    let quit = BackgroundMessage::Answered(Choice::Quit);
    assert_eq!(send(&mut model, quit.clone()), [Effect::Quit]);
    // Pressed twice, it was answered already.
    assert_eq!(send(&mut model, quit), []);
}

#[test]
fn a_thread_that_waits_for_the_user_lets_the_computer_sleep() {
    let mut model = model();
    assert!(keeps_awake(&model));
    let running: Vec<_> = model
        .threads
        .values()
        .filter(|thread| thread.status == Status::Running)
        .map(|thread| thread.id)
        .collect();
    for thread in running {
        settle(&mut model, thread);
    }
    assert_eq!(at_work(&model), 2);
    assert!(!keeps_awake(&model));

    let awaited = model.threads[&OPUS].awaited().unwrap();
    let entry = model.threads[&OPUS].conversation.get(awaited).unwrap();
    let EntryKind::Approval { asked, .. } = &entry.kind else {
        panic!("it asks to run something");
    };
    let decided = ThreadMessage::Decided {
        thread: OPUS,
        request: asked.request,
        decision: Decision::Deny,
    };
    threads(&mut model, decided);
    assert!(keeps_awake(&model));
    let off = SettingsMessage::StayAwakeChosen(false);
    update(&mut model, 0, Message::Settings(off));
    assert!(!keeps_awake(&model));
}

#[test]
fn one_that_nothing_could_bring_back_quits_with_its_window() {
    for chosen in WhenClosed::ALL {
        let mut model = model();
        model.settings.when_closed = chosen;
        model.background.unreached = true;
        assert_eq!(send(&mut model, BackgroundMessage::Closing), []);
        assert_eq!(asks(&model, MAIN), Some(Asks::Quitting));
        assert_eq!(open_windows(&model), [MAIN]);
        for thread in model.threads.keys().copied().collect::<Vec<_>>() {
            settle(&mut model, thread);
        }
        let closed = send(&mut model, BackgroundMessage::Closing);
        assert_eq!(closed, [Effect::Quit]);
    }
}
