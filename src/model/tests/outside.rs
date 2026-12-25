//! What the `618code` command asks of threads, and what it cannot do.

use super::*;
use crate::agent::{Limits, News, Permission, Slash, Slashes, SteerId};
use crate::instance::Asker;
use crate::instance::said::{Outcome as Ended, State, Went, Why};
use crate::model::aside::{Aside, Message as AsideMessage, Seen};
use crate::model::background::Message as BackgroundMessage;
use crate::model::outside::{
    Letter, Message as OutsideMessage, Time, find, keeps_waiting, line, list, one, refusal,
    steered, went, whole,
};
use crate::model::side_questions;
use crate::model::subagents::Busy;

const TIME: Time = Time {
    epoch: 1_800_000_000_000,
    now: 0,
};
/// It rests.
const NOTES: ThreadId = ThreadId(12);
/// Finished, and not looked at yet.
const CHART: ThreadId = ThreadId(3);

fn letter(text: &str) -> Letter {
    Letter {
        text: text.to_owned(),
        way: None,
        from: Asker::User,
    }
}

fn agents(from: ThreadId) -> Letter {
    Letter {
        from: Asker::Agent(from),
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

/// Whether who waits for the thread goes on to.
fn is_awaited(model: &Model, id: ThreadId) -> bool {
    keeps_waiting(model, 0, id) != Busy::No
}

fn give(model: &mut Model, id: ThreadId, permission: Permission) {
    model.desk_mut(id).unwrap().setup.permission = permission;
}

#[test]
fn a_message_is_never_taken_for_what_only_the_user_says() {
    let mut model = model();
    for (id, state) in [(OPUS, State::NeedsApproval), (LIMITS, State::NeedsAnswer)] {
        assert_eq!(line(&model, TIME, id).unwrap().state, state);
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
        // OMP ends a name there, and Rust has it for no white space.
        "/move\u{feff}/../tmp",
    ] {
        let why = refused(&mut model, RESTING, &letter(text));
        assert_eq!(why, Some(Why::IsCommand), "{text}");
    }
    let slashes = Slashes {
        offered: ["skill:tidy", "tools/build"]
            .map(|name| Slash {
                name: name.into(),
                about: "Does it".into(),
                takes: SharedString::default(),
                skill: name.starts_with("skill:"),
            })
            .into(),
    };
    report(&mut model, RESTING, [Event::Slashes(slashes)]);
    for text in ["/skill:none", "/tools/build all"] {
        let why = refused(&mut model, RESTING, &letter(text));
        assert_eq!(why, Some(Why::IsCommand), "{text}");
    }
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
    assert_eq!(line(&model, TIME, LOGIN).unwrap().queued, 4);

    // The turn ends, and three messages are still to go their way.
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let now = line(&model, TIME, LOGIN).unwrap();
    assert_eq!((now.state, now.outcome), (State::Waiting, None));
    assert!(is_awaited(&model, LOGIN));
    let taken = [1, 3].map(|id| Event::Steered(SteerId(id)));
    report(&mut model, LOGIN, taken);
    for left in [2, 1] {
        assert_eq!(line(&model, TIME, LOGIN).unwrap().queued, left);
        assert!(is_awaited(&model, LOGIN));
        report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    }
    assert!(is_awaited(&model, LOGIN));
    let failed = TurnOutcome::Failed("Out of tokens".into());
    report(&mut model, LOGIN, [Event::TurnEnded(failed)]);
    assert!(!is_awaited(&model, LOGIN));
    let end = line(&model, TIME, LOGIN).unwrap();
    assert_eq!((end.state, end.outcome), (State::Idle, Some(Ended::Failed)));
    assert_eq!(end.doing, "Out of tokens");
}

#[test]
fn a_message_to_a_thread_at_its_limit_waits_for_the_user_to_raise_that() {
    let mut model = model();
    let limits = Limits {
        warn: None,
        stop: Some(1.0),
    };
    threads(&mut model, ThreadMessage::LimitsChosen(RESTING, limits));
    send(&mut model, RESTING, letter("Go on"));
    let reached = Event::LimitReached { spent: None };
    let stopped = Event::TurnEnded(TurnOutcome::Stopped);
    report(&mut model, RESTING, [reached, stopped]);
    send(&mut model, RESTING, letter("And on"));
    assert_eq!(went(&model, RESTING, 0), Went::AtLimit);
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
    let rests = one(&next, TIME, LOGIN).unwrap();
    assert_eq!(
        (rests.thread.state, rests.thread.outcome),
        (State::Idle, None)
    );
    assert_eq!(rests.said, None);
    assert!(!is_awaited(&next, LOGIN));

    let sent = send(&mut next, LOGIN, letter("Go on"));
    assert!(matches!(orders(&sent)[..], [Command::Remember(_)]));
    assert_eq!(went(&next, LOGIN, 0), Went::Queue);
    assert!(is_awaited(&next, LOGIN));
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
        from: Asker::Agent(RESTING),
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
    assert!(
        list(&model, TIME, true)
            .iter()
            .all(|line| line.id != handed.0)
    );
    assert_eq!(line(&model, TIME, LOGIN).unwrap().subagents, 1);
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

#[test]
fn what_the_user_allowed_for_good_counts_as_more_until_that_is_over() {
    let mut model = model();
    // Both are to ask first.
    assert_eq!(refusal(&model, CHART, &agents(RESTING)), None);
    say(&mut model, CHART, "Go on");
    let ask = |model: &mut Model, decision| {
        let request = RequestId(9);
        let asked = ApprovalRequest {
            request,
            call: None,
            tool: command("make"),
            reason: "".into(),
            always: true,
        };
        report(model, CHART, [Event::ApprovalAsked(asked)]);
        let decided = ThreadMessage::Decided {
            thread: CHART,
            request,
            decision,
        };
        threads(model, decided);
    };
    ask(&mut model, Decision::AllowOnce);
    assert_eq!(refusal(&model, CHART, &agents(RESTING)), None);
    ask(&mut model, Decision::AllowAlways);
    let more = refused(&mut model, CHART, &agents(RESTING));
    assert_eq!(more, Some(Why::MorePermission));
    // The next turn is by the same process.
    report(&mut model, CHART, [Event::TurnEnded(TurnOutcome::Finished)]);
    say(&mut model, CHART, "Go on");
    let more = refused(&mut model, CHART, &agents(RESTING));
    assert_eq!(more, Some(Why::MorePermission));
    // Another begins, and says so.
    report(&mut model, CHART, [Event::SessionNamed("s-3".into())]);
    assert_eq!(refusal(&model, CHART, &agents(RESTING)), None);

    // Another permission takes one too.
    ask(&mut model, Decision::AllowAlways);
    report(&mut model, CHART, [Event::TurnEnded(TurnOutcome::Finished)]);
    give(&mut model, CHART, Permission::Edit);
    give(&mut model, RESTING, Permission::Edit);
    assert!(refusal(&model, CHART, &agents(RESTING)).is_some());
    say(&mut model, CHART, "Go on");
    assert_eq!(refusal(&model, CHART, &agents(RESTING)), None);
}

#[test]
fn who_cannot_be_told_from_an_agent_sends_nothing() {
    let mut model = model();
    let unknown = Letter {
        from: Asker::Unknown,
        ..letter("Go on")
    };
    let why = refused(&mut model, RESTING, &unknown);
    assert_eq!(why, Some(Why::OnlyUser));
}

#[test]
fn a_thread_out_of_the_way_is_marked_and_is_back_as_it_is_told_something() {
    let mut model = model();
    let until = TIME.epoch + 60_000;
    let seen = Seen::default();
    for message in [
        AsideMessage::Settled(RESTING, seen),
        AsideMessage::Snoozed(CHART, until, seen),
    ] {
        update(&mut model, 0, Message::Aside(message));
    }
    threads(&mut model, ThreadMessage::Muted(RESTING, true));
    threads(&mut model, ThreadMessage::Archived(ThreadId(10)));
    let lines = list(&model, TIME, true);
    let last = &lines[lines.len() - 3..];
    assert_eq!(
        [last[0].id, last[1].id, last[2].id],
        [CHART.0, RESTING.0, 10]
    );
    assert_eq!(last[0].snoozed_until, Some(until / 1_000));
    assert!(last[1].settled && last[1].muted && last[2].archived);
    assert_eq!(list(&model, TIME, false).len(), lines.len() - 1);
    assert_eq!(whole(&model).threads, lines.len() - 1);
    assert_eq!(find(&model, "flaky"), Ok(RESTING));

    for id in [RESTING, CHART] {
        assert!(model.threads[&id].aside.is_some());
        let sent = send(&mut model, id, letter("Go on"));
        assert!(matches!(orders(&sent)[..], [Command::Prompt { .. }]));
        assert_eq!(model.threads[&id].aside, None::<Aside>);
    }
}

#[test]
fn the_questions_about_a_thread_are_none_and_nobody_waits_for_one_at_its_limit() {
    let mut model = model();
    let before = list(&model, TIME, true).len();
    threads(&mut model, ThreadMessage::AskOnSide(LOGIN));
    let side = side_questions::of(&model, LOGIN).unwrap();
    assert_eq!(list(&model, TIME, true).len(), before);
    let none = find(&model, &side.0.to_string()).unwrap_err();
    assert_eq!(none.why, Why::NoThread);
    assert_eq!(
        refused(&mut model, side, &letter("Go on")),
        Some(Why::NoThread)
    );

    // What is asked there is nothing to wait for.
    let ended = |outcome| vec![Event::TurnEnded(outcome)];
    report(&mut model, LOGIN, ended(TurnOutcome::Finished));
    let asked = is_awaited(&model, LOGIN);
    let past = Event::Side(Box::new(Event::Remembered(Ok(Vec::new()))));
    report(&mut model, LOGIN, [past]);
    let draft = Draft {
        text: "Why?".to_owned(),
        ..Draft::default()
    };
    threads(&mut model, ThreadMessage::Prompted(side, draft));
    assert!(model.threads[&side].status.in_turn());
    assert_eq!(is_awaited(&model, LOGIN), asked);

    let limits = Limits {
        warn: None,
        stop: Some(1.0),
    };
    threads(&mut model, ThreadMessage::LimitsChosen(NOTES, limits));
    send(&mut model, NOTES, letter("Go on"));
    assert!(is_awaited(&model, NOTES));
    report(
        &mut model,
        NOTES,
        [Event::NotTaken, Event::LimitReached { spent: None }],
    );
    assert!(!is_awaited(&model, NOTES), "only the user lets it go on");
    let told = line(&model, TIME, NOTES).unwrap();
    assert_eq!((told.state, told.queued), (State::Idle, 1));
    assert_eq!(told.outcome, Some(Ended::Failed));
    assert_eq!(told.doing, "Reached its spending limit");
}
