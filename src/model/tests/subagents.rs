//! The agents a thread's own hands work to.

use super::*;
use crate::agent::{Limits, News, Permission, Spent, SubagentOrder, Task};
use crate::files::Found;
use crate::model::chrome::{self, Group};
use crate::model::folders::{Message as FolderMessage, Part};
use crate::model::settings::{Message as SettingsMessage, RunningSubagents};
use crate::model::subagents;
use crate::model::turns;
use crate::model::windows::Region;

fn told(model: &mut Model, name: &'static str, news: News) -> Outcome {
    let name = name.into();
    report(model, LOGIN, [Event::Subagent { name, news }])
}

fn did(model: &mut Model, name: &'static str, event: Event) -> Outcome {
    told(model, name, News::Did(Box::new(event)))
}

/// The thread's agent handed work to one of this name.
fn hand(model: &mut Model, name: &'static str) -> ThreadId {
    let known: Vec<_> = subagents::of(model, LOGIN);
    told(model, name, News::Began);
    let mut now = subagents::of(model, LOGIN).into_iter();
    now.find(|id| !known.contains(id)).expect("it is there")
}

/// The one of this name in a tab in front, and what it did so far told.
fn open(model: &mut Model, name: &'static str) -> ThreadId {
    let id = hand(model, name);
    windows(model, WindowMessage::Show(MAIN, tab(id)));
    let shown = threads(model, ThreadMessage::Shown(id));
    assert_eq!(asked(&shown), [&SubagentOrder::Follow]);
    did(model, name, Event::Remembered(Ok(Vec::new())));
    id
}

/// What is asked of them, by way of the thread's agent.
fn asked(outcome: &Outcome) -> Vec<&SubagentOrder> {
    let effects = outcome.effects.iter().filter_map(|effect| match effect {
        Effect::Order(Order {
            thread: LOGIN,
            command: Command::Subagent { order, .. },
        }) => Some(order),
        _ => None,
    });
    effects.collect()
}

#[test]
fn they_are_in_none_of_the_users_lists_and_not_kept() {
    let mut model = model();
    let groups = |model: &Model| Group::ALL.map(|of| chrome::group(model, of));
    let lists = |model: &Model| {
        (
            select::by_project(model),
            select::counts(model),
            groups(model),
            model.recent.clone(),
        )
    };
    let (before, work) = (lists(&model), serde_json::to_value(model.work(0)).unwrap());
    let layout_before = model.layout();
    let id = open(&mut model, "Reader");
    assert_eq!(lists(&model), before);
    let search = chrome::Message::SearchChanged(MAIN, "reader".into());
    update(&mut model, 0, Message::Chrome(search));
    assert!(chrome::found(&model, MAIN).is_empty());

    let kept = serde_json::to_value(model.work(0)).unwrap();
    assert_eq!(kept["threads"], work["threads"]);
    let kept = serde_json::to_string(&model.layout()).unwrap();
    assert!(!kept.contains(&tab(id).slug()), "{kept}");
    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    assert_eq!(model.layout(), layout_before);
}

#[test]
fn the_window_goes_on_about_the_thread_that_one_works_for() {
    let mut model = model();
    open(&mut model, "Reader");
    assert_eq!(select::current(&model, MAIN), Some(LOGIN));
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    assert_eq!(select::current(&model, MAIN), Some(LOGIN));
}

#[test]
fn those_that_work_come_first() {
    let mut model = model();
    let [one, two] = ["One", "Two"].map(|name| hand(&mut model, name));
    assert_eq!(subagents::of(&model, LOGIN), [one, two]);
    did(&mut model, "One", Event::TurnEnded(TurnOutcome::Finished));
    assert_eq!(subagents::of(&model, LOGIN), [two, one]);
    assert_eq!(subagents::counts(&model, LOGIN), (2, 1));
    // It may be given more to do.
    assert_eq!(hand_again(&mut model, "One"), (2, 2));
}

fn hand_again(model: &mut Model, name: &'static str) -> (usize, usize) {
    told(model, name, News::Began);
    subagents::counts(model, LOGIN)
}

#[test]
fn one_works_on_while_the_thread_rests_and_is_stopped_alone() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let chunk = did(&mut model, "Reader", Event::TextChunk("One".into()));
    assert_eq!(chunk.reach, Reach::Model);
    model.take_touched();
    // It streams as any thread does: into its own entry.
    let chunk = did(&mut model, "Reader", Event::TextChunk(" two".into()));
    assert_eq!(chunk.reach, Reach::Entries);
    assert_eq!(model.take_touched().len(), 1);

    say(&mut model, LOGIN, "Go on");
    let effects = key(&mut model, MAIN, Action::Stop);
    let stopped = Outcome::from(effects);
    assert_eq!(asked(&stopped), [&SubagentOrder::Stop]);
    assert!(!model.threads[&id].status.in_turn());
    assert!(model.threads[&LOGIN].status.in_turn());
}

#[test]
fn what_it_is_told_leaves_the_field_and_is_back_where_it_is_refused() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    let sent = say_to(&mut model, id, "Faster");
    assert_eq!(asked(&sent), [&SubagentOrder::Tell("Faster".into())]);
    // Pressed again before it is there, it goes out once.
    let again = threads(&mut model, ThreadMessage::Sent(id));
    assert!(asked(&again).is_empty());
    assert!(model.threads[&id].conversation.is_empty());
    let began = model.threads[&id].turn_began;
    told(&mut model, "Reader", News::Told("Faster".into()));
    assert!(matches!(last(&model, id), EntryKind::User { text, .. } if text.as_str() == "Faster"));
    assert_eq!(model.threads[&id].turn_began, began);

    say_to(&mut model, id, "Slower");
    let typed = |text: &str| ThreadMessage::DraftChanged(id, text.to_owned());
    threads(&mut model, typed("And"));
    let (text, why) = ("Slower".into(), "It is busy.".into());
    told(&mut model, "Reader", News::Refused { text, why });
    assert_eq!(model.threads[&id].desk.draft.text, "Slower\n\nAnd");
    assert_eq!(
        subagents::refused(&model, id).as_deref(),
        Some("It is busy.")
    );
    threads(&mut model, typed("Slower"));
    assert_eq!(subagents::refused(&model, id), None);

    // One that ended takes no more.
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    did(&mut model, "Reader", ended);
    assert!(asked(&say_to(&mut model, id, "Once more")).is_empty());
}

#[test]
fn a_message_it_has_once_its_tab_closed_is_not_there_twice() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    say_to(&mut model, id, "Faster");
    let close = WindowMessage::Tabs(MAIN, TabMessage::Close(tab(id)));
    windows(&mut model, close);
    told(&mut model, "Reader", News::Told("Faster".into()));
    assert!(model.threads[&id].conversation.is_empty());
}

#[test]
fn a_message_to_one_that_works_is_a_part_of_its_turn() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    let file =
        |path: &'static str| Tool::Write([crate::agent::FileDiff::written(path, "x")].into());
    let call = |model: &mut Model, number, tool, ends| {
        let call = CallId(number);
        did(model, "Reader", Event::ToolStarted { call, tool });
        if ends {
            let succeeded = true;
            did(model, "Reader", Event::ToolEnded { call, succeeded });
        }
    };
    let step = |state| {
        let text = "Look".into();
        Event::PlanChanged(vec![PlanStep { text, state }])
    };
    did(&mut model, "Reader", step(StepState::Doing));
    call(&mut model, 9_001, file("a.txt"), true);
    call(&mut model, 9_002, command("make"), false);
    say_to(&mut model, id, "Faster");
    told(&mut model, "Reader", News::Told("Faster".into()));
    did(&mut model, "Reader", step(StepState::Done));
    threads(&mut model, ThreadMessage::Stopped(id));

    let conversation = &model.threads[&id].conversation;
    let kinds = || conversation.iter().map(|(_, entry)| &entry.kind);
    let runs = |kind: &EntryKind| matches!(kind, EntryKind::Tool(call) if call.state == CallState::Running);
    assert!(!kinds().any(runs));
    let plans = kinds().filter(|kind| matches!(kind, EntryKind::Plan(_)));
    assert_eq!(plans.count(), 1);
    let (end, _) = conversation.last().unwrap();
    let turn = conversation.turn_of(end).unwrap();
    let work = turns::work(&model, id, turn.first).unwrap();
    assert_eq!((work.steps, work.changed.len()), (3, 1));
}

#[test]
fn what_one_said_is_let_go_of_with_its_tab_and_asked_for_again() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    did(&mut model, "Reader", Event::TextChunk("One".into()));
    // It only goes elsewhere.
    let moved = windows(&mut model, WindowMessage::Moved(tab(id), None));
    assert!(asked(&moved).is_empty());
    let window = model.windows.window_of(tab(id)).unwrap();
    let close = WindowMessage::Tabs(window, TabMessage::Close(tab(id)));
    assert_eq!(asked(&windows(&mut model, close)), [&SubagentOrder::Leave]);
    assert!(model.threads[&id].conversation.is_empty());

    // It ends before what it said is there again.
    windows(&mut model, WindowMessage::Show(MAIN, tab(id)));
    let shown = threads(&mut model, ThreadMessage::Shown(id));
    assert_eq!(asked(&shown), [&SubagentOrder::Follow]);
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    did(&mut model, "Reader", ended.clone());
    let past = |event| Past::Event { at: 1_500, event };
    let past = [
        Event::Woke,
        Event::TextChunk("One".into()),
        Event::TextEnded,
        ended,
    ]
    .map(past);
    did(&mut model, "Reader", Event::Remembered(Ok(past.into())));
    let thread = &model.threads[&id];
    assert_eq!(thread.conversation.len(), 2);
    assert!(!thread.status.in_turn());
    assert_eq!(
        subagents::ended(&model, id).as_deref(),
        Some("Finished"),
        "it says so under its conversation"
    );
}

#[test]
fn they_go_with_the_thread_as_it_is_archived() {
    let mut model = model();
    let id = open(&mut model, "Reader");
    hand(&mut model, "Reader.Inner");
    let archived = threads(&mut model, ThreadMessage::Archived(LOGIN));
    assert!(orders(&archived).contains(&&Command::Leave));
    assert!(subagents::of(&model, LOGIN).is_empty());
    assert!(!model.threads.contains_key(&id));
    assert_eq!(model.windows.window_of(tab(id)), None);
    assert!(!layout(&model, MAIN).contains(&tab(id).slug()));
}

#[test]
fn a_task_is_told_by_its_few_words_or_its_first_line_that_says_something() {
    let mut model = model();
    let id = hand(&mut model, "Reader");
    let mut line = |about: &'static str, whole: &'static str| {
        let (about, whole) = (about.into(), whole.into());
        told(&mut model, "Reader", News::Tasked(Task { about, whole }));
        subagents::task_line(&model, id).to_string()
    };
    let whole = "# Target\n\nRead `a.txt`\nand b.txt";
    assert_eq!(line("Read two files", whole), "Read two files");
    assert_eq!(line("", whole), "Read a.txt");
    assert_eq!(line("", "# Only this"), "# Only this");
}

#[test]
fn a_folder_in_sight_is_looked_at_as_one_uses_its_tools() {
    let mut model = model();
    hand(&mut model, "Reader");
    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    let used = |model: &mut Model| told(model, "Reader", News::Used).effects;
    assert_eq!(used(&mut model), []);
    let project = model.desk(LOGIN).unwrap().project;
    windows(
        &mut model,
        WindowMessage::SidebarToggled(MAIN, Region::Folder),
    );
    let seen = [Part::Files, Part::Changes];
    let found = Found {
        folder: model.project(project).unwrap().folder.clone(),
        ..Found::default()
    };
    for part in seen {
        let began = FolderMessage::LookBegan(project, part);
        update(&mut model, 0, Message::Folders(began));
        let looked = FolderMessage::Looked(project, part, found.clone());
        update(&mut model, 0, Message::Folders(looked));
    }
    let look = Effect::LookAtFolder(project, seen.into());
    assert_eq!(used(&mut model), [look]);
}

#[test]
fn what_one_took_is_the_same_each_time_its_tab_opens() {
    let request = || {
        Event::Spent(Spent {
            given: 100,
            ..Spent::default()
        })
    };
    let ended = || Event::TurnEnded(TurnOutcome::Finished);
    let given = |model: &Model, id| match last(model, id) {
        EntryKind::TurnEnd { spent, .. } => spent.given,
        other => panic!("it ended, not {other:?}"),
    };
    let past = |events: Vec<Event>| {
        let events = [Event::Woke].into_iter().chain(events);
        let past = events.map(|event| Past::Event { at: 1_500, event });
        Event::Remembered(Ok(past.collect()))
    };
    let close = |model: &mut Model, id| {
        windows(model, WindowMessage::Tabs(MAIN, TabMessage::Close(tab(id))));
    };
    let show = |model: &mut Model, id, past| {
        windows(model, WindowMessage::Show(MAIN, tab(id)));
        threads(model, ThreadMessage::Shown(id));
        did(model, "Reader", past);
    };
    let mut model = model();
    let id = open(&mut model, "Reader");
    did(&mut model, "Reader", request());
    // Closed while it works, and opened again as it still does.
    close(&mut model, id);
    show(&mut model, id, past(vec![request(), request()]));
    did(&mut model, "Reader", request());
    did(&mut model, "Reader", ended());
    assert_eq!(given(&model, id), 300);
    close(&mut model, id);
    let all = || past(vec![request(), request(), request(), ended()]);
    show(&mut model, id, all());
    assert_eq!(given(&model, id), 300);

    // It ends while its tab is closed, and is heard of a little longer.
    told(&mut model, "Reader", News::Began);
    did(&mut model, "Reader", request());
    close(&mut model, id);
    did(&mut model, "Reader", request());
    did(&mut model, "Reader", ended());
    show(&mut model, id, all());
    assert_eq!(given(&model, id), 300);
}

/// What the thread's agent was told to go on with, and with which permission.
fn prompted(outcome: &Outcome) -> Vec<(&str, Permission)> {
    let effects = outcome.effects.iter().filter_map(|effect| match effect {
        Effect::Order(Order {
            thread: LOGIN,
            command: Command::Prompt { text, setup, .. },
        }) => Some((text.as_str(), setup.permission)),
        _ => None,
    });
    effects.collect()
}

/// Its agent handed work to one and rests, with another permission chosen.
fn permission_changed() -> Model {
    let mut model = model();
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    choose(&mut model, Permission::Edit);
    assert_eq!(
        prompted(&say(&mut model, LOGIN, "Go")),
        [("Go", Permission::Edit)]
    );
    hand(&mut model, "Reader");
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    choose(&mut model, Permission::Full);
    model
}

fn choose(model: &mut Model, permission: Permission) -> Outcome {
    threads(model, ThreadMessage::PermissionChosen(LOGIN, permission))
}

#[test]
fn a_message_that_would_end_them_waits_until_what_came_of_them_is_taken_in() {
    let mut model = permission_changed();
    assert_eq!(prompted(&say(&mut model, LOGIN, "Next")), []);
    assert_eq!(prompted(&say(&mut model, LOGIN, "Then")), []);
    assert!(subagents::waited_for(&model, LOGIN));

    // They end at 2 s; the agent is woken by that, and sends nothing then.
    let ended = did(
        &mut model,
        "Reader",
        Event::TurnEnded(TurnOutcome::Finished),
    );
    assert_eq!(prompted(&ended), []);
    assert!(ended.effects.contains(&Effect::GoOnAfter(LOGIN, 3_000)));
    let go_on = |model: &mut Model| {
        let message = Message::Threads(ThreadMessage::GoOn(LOGIN));
        update(model, 5_000, message)
    };
    report(&mut model, LOGIN, [Event::Woke]);
    assert_eq!(prompted(&go_on(&mut model)), []);
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert_eq!(prompted(&go_on(&mut model)), [("Next", Permission::Full)]);
    // The other one waits for that turn, as ever.
    assert!(!subagents::waited_for(&model, LOGIN));
    let ended = report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert_eq!(prompted(&ended), [("Then", Permission::Full)]);
}

#[test]
fn a_message_need_not_wait_for_them_under_the_same_permission_or_if_they_may_end() {
    let mut model = permission_changed();
    say(&mut model, LOGIN, "Next");
    let back = choose(&mut model, Permission::Edit);
    assert_eq!(prompted(&back), [("Next", Permission::Edit)]);

    let mut model = permission_changed();
    say(&mut model, LOGIN, "Next");
    let end = SettingsMessage::SubagentsChosen(RunningSubagents::End);
    let ended = update(&mut model, 1_000, Message::Settings(end));
    assert_eq!(prompted(&ended), [("Next", Permission::Full)]);
}

/// Whether the agent is told to keep to this permission from now on.
fn binds(outcome: &Outcome, permission: Permission) -> bool {
    outcome.effects.iter().any(|effect| match effect {
        Effect::Order(Order {
            thread: LOGIN,
            command: Command::Permit(setup),
        }) => setup.permission == permission,
        _ => false,
    })
}

#[test]
fn less_than_an_agent_has_is_told_at_once_and_what_works_with_more_is_said_to() {
    let mut model = permission_changed();
    let has = |permission| Event::RunsWith(Some((permission, Limits::default())));
    // It has less than was chosen: that waits for the next message.
    assert!(!binds(
        &choose(&mut model, Permission::Full),
        Permission::Full
    ));
    assert!(binds(&choose(&mut model, Permission::Ask), Permission::Ask));
    assert_eq!(subagents::outlived(&model, LOGIN), None);
    report(&mut model, LOGIN, [has(Permission::Edit)]);
    let outlived = |model: &Model| subagents::outlived(model, LOGIN);
    assert_eq!(outlived(&model), Some(Permission::Edit));
    // Given back, it is told that too, and nothing is said any more.
    let back = choose(&mut model, Permission::Edit);
    assert!(binds(&back, Permission::Edit));
    assert_eq!(outlived(&model), None);

    choose(&mut model, Permission::Ask);
    report(&mut model, LOGIN, [has(Permission::Edit)]);
    assert_eq!(prompted(&say(&mut model, LOGIN, "Next")), []);
    // With the process gone there is nothing to wait for.
    let gone = report(&mut model, LOGIN, [Event::RunsWith(None)]);
    assert_eq!(prompted(&gone), [("Next", Permission::Ask)]);
    // That one is told late is not of the one that began since.
    report(&mut model, LOGIN, [Event::RunsWith(None)]);
    let end = Event::TurnEnded(TurnOutcome::Finished);
    report(&mut model, LOGIN, [end]);
    choose(&mut model, Permission::Full);
    hand(&mut model, "Other");
    assert_eq!(prompted(&say(&mut model, LOGIN, "Then")), []);
}

#[test]
fn a_profile_that_may_do_less_binds_as_a_permission_does() {
    let mut model = permission_changed();
    let profile = model.settings.profiles[0].id;
    assert_eq!(model.settings.profiles[0].permission, Permission::Ask);
    let chosen = threads(&mut model, ThreadMessage::ProfileChosen(LOGIN, profile));
    assert!(binds(&chosen, Permission::Ask));
}
