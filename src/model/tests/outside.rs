//! What the `618code` command asks of threads, and what it cannot do.

use super::*;
use crate::agent::{News, Permission, Slash, Slashes, SteerId};
use crate::instance::said::{Outcome as Ended, State, Went, Why};
use crate::model::background::Message as BackgroundMessage;
use crate::model::outside::{
    Letter, Message as OutsideMessage, find, is_waited_for, line, list, one, refusal, steered,
    went, whole,
};

/// Finished, and not looked at yet.
const CHART: ThreadId = ThreadId(3);

fn letter(text: &str) -> Letter {
    Letter {
        text: text.to_owned(),
        way: None,
        from: None,
    }
}

fn agents(from: ThreadId) -> Letter {
    Letter {
        from: Some(from),
        ..letter("Go on")
    }
}

fn send(model: &mut Model, id: ThreadId, letter: Letter) -> Outcome {
    let message = OutsideMessage::Sent(id, letter);
    update(model, 1_000, Message::Outside(message))
}

/// Why it is not sent. That is so whoever asks for it.
fn refused(model: &mut Model, id: ThreadId, letter: &Letter) -> Option<Why> {
    let refused = refusal(model, id, letter)?;
    let kept = model.work(0);
    let outcome = send(model, id, letter.clone());
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert_eq!(model.work(0), kept);
    Some(refused.why)
}

fn give(model: &mut Model, id: ThreadId, permission: Permission) {
    model.desk_mut(id).unwrap().setup.permission = permission;
}

#[test]
fn a_message_is_never_taken_for_what_only_the_user_says() {
    let mut model = model();
    for (id, state) in [(OPUS, State::NeedsApproval), (LIMITS, State::NeedsAnswer)] {
        assert_eq!(line(&model, 0, id).unwrap().state, state);
        let why = refused(&mut model, id, &letter("Yes"));
        assert_eq!(why, Some(Why::NeedsUser));
        assert!(model.threads[&id].awaited().is_some());
    }
    for text in [
        "/permission full",
        "/new Go on",
        "  /model opus",
        "/stop",
        "/compact",
        "/approvals off",
    ] {
        let why = refused(&mut model, RESTING, &letter(text));
        assert_eq!(why, Some(Why::IsCommand), "{text}");
    }
    let slashes = Slashes {
        offered: vec![Slash {
            name: "skill:tidy".into(),
            about: "Tidies".into(),
            takes: SharedString::default(),
            skill: true,
        }],
    };
    report(&mut model, RESTING, [Event::Slashes(slashes)]);
    let why = refused(&mut model, RESTING, &letter("/skill:none"));
    assert_eq!(why, Some(Why::IsCommand));
    for text in ["/skill:tidy src", "/etc/hosts is wrong"] {
        assert!(refusal(&model, RESTING, &letter(text)).is_none(), "{text}");
    }

    threads(&mut model, ThreadMessage::Archived(RESTING));
    let why = refused(&mut model, RESTING, &letter("Go on"));
    assert_eq!(why, Some(Why::Archived));
}

#[test]
fn what_is_typed_and_read_in_the_thread_stays_as_it_is() {
    let mut model = model();
    let draft = ThreadMessage::DraftChanged(RESTING, "Half a".into());
    threads(&mut model, draft);
    let place = Scroll::At {
        row: Row::Entry(EntryId(3)),
        offset: 4.0,
    };
    model.threads.get_mut(&RESTING).unwrap().view.scroll = place;
    let sent = send(&mut model, RESTING, letter("Go on"));
    assert!(matches!(orders(&sent)[..], [Command::Prompt { text, .. }] if text == "Go on"));
    assert_eq!(went(&model, RESTING, 0), Went::Now);
    let thread = &model.threads[&RESTING];
    assert_eq!(thread.desk.draft.text, "Half a");
    assert_eq!(thread.view.scroll, place);
}

#[test]
fn it_goes_the_way_that_is_set_or_asked_for_and_is_waited_for_until_its_end() {
    let mut model = model();
    // The first message has it known what the turn runs with.
    let way = |way| Letter {
        way: Some(way),
        ..letter("Go on")
    };
    for (set, asked, comes) in [
        (Sending::Steer, letter("Go on"), Went::Steer),
        (Sending::Steer, way(Sending::Queue), Went::Queue),
        (Sending::Queue, way(Sending::Steer), Went::Steer),
        (Sending::Queue, letter("Go on"), Went::Queue),
    ] {
        model.settings.sending = set;
        let before = steered(&model, LOGIN);
        send(&mut model, LOGIN, asked);
        assert_eq!(went(&model, LOGIN, before), comes);
    }
    assert_eq!(line(&model, 0, LOGIN).unwrap().queued, 4);

    // The turn ends, and three messages are still to go their way.
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let now = line(&model, 0, LOGIN).unwrap();
    assert_eq!((now.state, now.outcome), (State::Waiting, None));
    assert!(!is_waited_for(&model, LOGIN));
    let taken = [1, 3].map(|id| Event::Steered(SteerId(id)));
    report(&mut model, LOGIN, taken);
    for left in [2, 1] {
        assert_eq!(line(&model, 0, LOGIN).unwrap().queued, left);
        assert!(!is_waited_for(&model, LOGIN));
        report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    }
    assert!(!is_waited_for(&model, LOGIN));
    let failed = TurnOutcome::Failed("Out of tokens".into());
    report(&mut model, LOGIN, [Event::TurnEnded(failed)]);
    assert!(is_waited_for(&model, LOGIN));
    let end = line(&model, 0, LOGIN).unwrap();
    assert_eq!((end.state, end.outcome), (State::Idle, Some(Ended::Failed)));
    assert_eq!(end.doing, "Out of tokens");
}

#[test]
fn a_thread_of_the_last_run_is_read_before_it_is_told_something() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::SessionNamed("s-1".into())]);
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work: Work = serde_json::from_str(&kept).unwrap();
    let mut next = Model::new(Settings::default(), &work, 0, None);
    next.projects = model.projects;

    // How it ended is not known, and is not said to be.
    let rests = one(&next, 0, LOGIN).unwrap();
    assert_eq!(
        (rests.thread.state, rests.thread.outcome),
        (State::Idle, None)
    );
    assert_eq!(rests.said, None);
    assert!(is_waited_for(&next, LOGIN));

    let sent = send(&mut next, LOGIN, letter("Go on"));
    assert!(matches!(orders(&sent)[..], [Command::Remember(_)]));
    assert_eq!(went(&next, LOGIN, 0), Went::Queue);
    assert!(!is_waited_for(&next, LOGIN));
    let past = vec![
        Past::Prompt {
            at: -5_000,
            text: "Fix it".into(),
        },
        Past::Event {
            at: -4_000,
            event: Event::TurnEnded(TurnOutcome::Finished),
        },
    ];
    let read = report(&mut next, LOGIN, [Event::Remembered(Ok(past))]);
    assert!(matches!(orders(&read)[..], [Command::Prompt { text, .. }] if text == "Go on"));
    let said = next.threads[&LOGIN].conversation.iter();
    let said = said.filter_map(|(_, entry)| match &entry.kind {
        EntryKind::User { text, .. } => Some(text.to_string()),
        _ => None,
    });
    assert_eq!(said.collect::<Vec<_>>(), ["Fix it", "Go on"]);
}

#[test]
fn an_agent_writes_to_no_thread_that_may_do_more_and_says_who_it_is() {
    let mut model = model();
    give(&mut model, CHART, Permission::Edit);
    let own = refused(&mut model, CHART, &agents(CHART));
    assert_eq!(own, Some(Why::OwnThread));
    give(&mut model, RESTING, Permission::Full);
    let more = refused(&mut model, RESTING, &agents(CHART));
    assert_eq!(more, Some(Why::MorePermission));
    // One that is gone has none.
    let gone = refused(&mut model, RESTING, &agents(ThreadId(99)));
    assert_eq!(gone, Some(Why::MorePermission));

    // What it runs with counts as well as what is chosen for its next turn,
    // on both sides.
    say(&mut model, RESTING, "Go on");
    give(&mut model, RESTING, Permission::Ask);
    let runs = refused(&mut model, RESTING, &agents(CHART));
    assert_eq!(runs, Some(Why::MorePermission));
    say(&mut model, CHART, "Go on");
    give(&mut model, CHART, Permission::Full);
    let runs = refused(&mut model, RESTING, &agents(CHART));
    assert_eq!(runs, Some(Why::MorePermission));

    // To one that may do no more, but not as the user, nor with a skill.
    let skill = Letter {
        from: Some(RESTING),
        ..letter("/skill:tidy")
    };
    assert_eq!(refused(&mut model, CHART, &skill), Some(Why::IsCommand));
    send(&mut model, CHART, agents(RESTING));
    let Some(draft) = model.threads[&CHART].queue.first() else {
        panic!("another permission was chosen, so it waits");
    };
    let text = &draft.draft.text;
    assert!(text.starts_with("[From the agent of thread 8, \"Flaky checkout test\""));
    assert!(text.ends_with("\n\nGo on"));
}

#[test]
fn a_thread_is_found_by_its_number_or_by_how_only_its_title_begins() {
    let mut model = model();
    let found = |model: &Model, name: &str| find(model, name).map_err(|of| of.why);
    assert_eq!(found(&model, "8"), Ok(RESTING));
    assert_eq!(found(&model, " fix LOG"), Ok(LOGIN));
    assert_eq!(found(&model, ""), Err(Why::NoThread));
    assert_eq!(found(&model, "login"), Err(Why::NoThread));
    let several = find(&model, "C").unwrap_err();
    assert_eq!(several.why, Why::SeveralThreads);
    let named = ["3  Chart axis (lattice)", "5  Cover art", "6  Crosshair"];
    assert!(
        named.iter().all(|line| several.error.contains(line)),
        "{}",
        several.error
    );

    // A whole title goes first, and one that is a number is no number's.
    for (id, title) in [(9, "Chart"), (10, "404 page")] {
        model.threads.get_mut(&ThreadId(id)).unwrap().title = title.into();
    }
    assert_eq!(found(&model, "chart"), Ok(ThreadId(9)));
    assert_eq!(found(&model, "404"), Err(Why::NoThread));
    assert_eq!(found(&model, "404 p"), Ok(ThreadId(10)));
    // An archived one is found by its number alone.
    threads(&mut model, ThreadMessage::Archived(ThreadId(9)));
    assert_eq!(found(&model, "chart"), Ok(CHART));
    assert_eq!(found(&model, "9"), Ok(ThreadId(9)));
}

#[test]
fn a_subagent_is_no_thread_here() {
    let mut model = model();
    let started = Event::Subagent {
        name: "Look".into(),
        news: News::Began,
    };
    report(&mut model, LOGIN, [started]);
    let (&handed, _) = model.threads.last_key_value().unwrap();
    assert!(model.threads[&handed].parent.is_some());
    let by_name = find(&model, "Look").unwrap_err();
    let by_number = find(&model, &handed.0.to_string()).unwrap_err();
    assert_eq!([by_name.why, by_number.why], [Why::NoThread; 2]);
    let why = refused(&mut model, handed, &letter("Go on"));
    assert_eq!(why, Some(Why::NoThread));
    assert!(list(&model, 0, true).iter().all(|line| line.id != handed.0));
    assert_eq!(line(&model, 0, LOGIN).unwrap().subagents, 1);
}

#[test]
fn a_thread_that_is_opened_is_in_front_with_its_window() {
    let mut model = model();
    update(
        &mut model,
        0,
        Message::Background(BackgroundMessage::Closing),
    );
    assert!(!whole(&model).window);
    let open = Message::Outside(OutsideMessage::Opened(RESTING));
    let effects = update(&mut model, 0, open).effects;
    assert!(effects.contains(&Effect::FocusWindow(MAIN)));
    assert!(whole(&model).window);
    assert_eq!(select::focused(&model, MAIN), Some(tab(RESTING)));
}
