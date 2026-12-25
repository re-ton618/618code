//! What is typed after a slash, and what the app's own commands do.

use super::*;
use crate::agent::{Agent, Effort, Permission, Slash, Slashes};
use crate::model::commands::Choice;
use crate::model::commands::{self, Command as Offer, Message as CommandMessage};

/// The test world, with what an agent knows in the folder of the first.
fn known() -> Model {
    let mut model = model();
    let slash = |name: &'static str| Slash {
        name: name.into(),
        about: "Does it".into(),
        takes: SharedString::default(),
        skill: name.starts_with("skill:"),
    };
    let slashes = Slashes {
        offered: ["compact", "new", "skill:greet", "skill:tidy"]
            .map(slash)
            .into(),
    };
    report(&mut model, LOGIN, [Event::Slashes(slashes)]);
    model
}

fn names(offers: Vec<Offer>) -> Vec<String> {
    offers.iter().map(|of| of.name.to_string()).collect()
}

fn prompts(outcome: &Outcome) -> Vec<String> {
    let texts = orders(outcome).into_iter().filter_map(|order| match order {
        Command::Prompt { text, .. } => Some(text.to_string()),
        _ => None,
    });
    texts.collect()
}

fn typed(model: &Model, thread: ThreadId) -> &str {
    &model.threads[&thread].desk.draft.text
}

#[test]
fn a_new_thread_takes_the_place_of_the_one_it_is_like() {
    let mut model = model();
    model.settings.sending = Sending::Queue;
    threads(&mut model, ThreadMessage::EffortChosen(LOGIN, Effort::High));
    threads(
        &mut model,
        ThreadMessage::PermissionChosen(LOGIN, Permission::Edit),
    );
    let file = SharedString::from("/tmp/a.log");
    threads(
        &mut model,
        ThreadMessage::Attached(LOGIN, vec![file.clone()]),
    );
    say_to(&mut model, LOGIN, "And the tests");
    threads(
        &mut model,
        ThreadMessage::Attached(LOGIN, vec![file.clone()]),
    );

    let begun = say_to(&mut model, LOGIN, "/new");
    let new = select::current(&model, MAIN).unwrap();
    let ThreadId(number) = new;
    let place = format!("h(t(thread-{number}*,thread-2,agents))");
    assert_eq!(layout(&model, MAIN), place);
    assert!(begun.effects.contains(&Effect::FocusComposer(new)));
    assert!(orders(&begun).is_empty(), "nothing is told or stopped");
    let desk = |id: ThreadId| &model.threads[&id].desk;
    assert_eq!(desk(new).setup, desk(LOGIN).setup);
    assert_eq!(desk(new).project, desk(LOGIN).project);
    assert!(!model.threads[&new].begun());
    // The files that were to go along come along.
    assert_eq!(desk(new).draft.files, [file]);
    assert!(desk(LOGIN).draft.is_empty());

    // The one before it works on, and sends what waits.
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    assert!(select::by_project(&model)[0].1.contains(&LOGIN));
    let ended = report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert_eq!(prompts(&ended), ["And the tests"]);
}

#[test]
fn what_follows_new_is_its_first_message() {
    let mut model = model();
    // Alone in a window of its own, that stays.
    windows(&mut model, WindowMessage::Moved(tab(RESTING), None));
    windows(&mut model, WindowMessage::Show(MAIN, tab(RESTING)));
    windows(&mut model, WindowMessage::Moved(tab(RESTING), None));
    let window = model.windows.window_of(tab(RESTING)).unwrap();
    assert!(!window.is_main());
    let sent = say_to(&mut model, RESTING, "/clear Look at\nthe tests");
    assert_eq!(prompts(&sent), ["Look at\nthe tests"]);
    let new = select::current(&model, window).unwrap();
    assert_ne!(new, RESTING);
    assert_eq!(model.threads[&new].status, Status::Running);
    assert_eq!(model.threads[&new].title.as_str(), "Look at");

    // In a thread nothing was said in, that one goes.
    let empty = |model: &mut Model| {
        say_to(model, new, "/new");
        select::current(model, window).unwrap()
    };
    let first = empty(&mut model);
    say_to(&mut model, first, "/new");
    assert!(!model.threads.contains_key(&first));
}

#[test]
fn the_apps_own_act_at_once_and_are_not_sent() {
    let mut model = known();
    let does = |model: &mut Model, text: &str| {
        let outcome = say_to(model, LOGIN, text);
        assert!(prompts(&outcome).is_empty(), "{text}");
        assert!(model.threads[&LOGIN].queue.is_empty(), "{text}");
        assert_eq!(typed(model, LOGIN), "", "{text}");
        outcome.effects
    };
    let setup = |model: &Model| model.threads[&LOGIN].desk.setup.clone();

    does(&mut model, "/effort high");
    assert_eq!(setup(&model).effort, Effort::High);
    does(&mut model, "/permission full");
    assert_eq!(setup(&model).permission, Permission::Full);
    // A word that is clearly one.
    does(&mut model, "/model Flash");
    assert_eq!(setup(&model).model.as_str(), "google/flash");
    does(&mut model, "/switch anthropic sonnet");
    assert_eq!(setup(&model).model.as_str(), "anthropic/sonnet");
    // What is not is chosen in the panel, or in the menu beside it.
    for (text, opens) in [
        ("/model", Effect::OpenSetup(LOGIN, Choice::Model)),
        ("/effort", Effect::OpenSetup(LOGIN, Choice::Effort)),
        ("/permission", Effect::OpenPermissions(LOGIN)),
    ] {
        let before = setup(&model);
        assert!(does(&mut model, text).contains(&opens), "{text}");
        assert_eq!(setup(&model), before, "{text}");
    }
    assert!(does(&mut model, "/attach").contains(&Effect::ChooseFiles(LOGIN)));
    does(&mut model, "/stop");
    assert_eq!(model.threads[&LOGIN].status, Status::Idle);
}

#[test]
fn a_skill_is_sent_by_its_name_alone_or_looked_for() {
    let mut model = known();
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    // Nothing of these is for the model.
    let sent = say_to(&mut model, LOGIN, "/skill");
    let sent = unseen(&mut model, sent);
    assert!(sent.effects.contains(&Effect::FocusComposer(LOGIN)));
    assert_eq!(typed(&model, LOGIN), "/skill:");
    assert!(!model.can_send(LOGIN));
    let sent = say_to(&mut model, LOGIN, "/skill none of it");
    unseen(&mut model, sent);
    assert_eq!(typed(&model, LOGIN), "/skill:none of it");
    assert!(!model.can_send(LOGIN));
    assert!(commands::refused(&model, LOGIN).is_some());
    // While it is typed there is nothing to say of it.
    threads(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "/skill:gre".into()),
    );
    assert!(!model.can_send(LOGIN));
    assert_eq!(commands::refused(&model, LOGIN), None);

    let sent = say_to(&mut model, LOGIN, "/skill greet Ann");
    assert_eq!(prompts(&sent), ["/skill:greet Ann"]);
}

#[test]
fn what_names_no_command_is_a_message_and_what_harms_is_none() {
    let mut model = known();
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let sent = say_to(&mut model, LOGIN, "/etc/hosts is wrong");
    assert_eq!(prompts(&sent), ["/etc/hosts is wrong"]);
    // An agent's own waits as any message does.
    say_to(&mut model, LOGIN, "/compact");
    assert_eq!(model.threads[&LOGIN].queue.len(), 1);

    let refused = say_to(&mut model, LOGIN, "/move /tmp");
    assert_eq!(refused, Outcome::from(Reach::Nothing));
    assert_eq!(typed(&model, LOGIN), "/move /tmp");
    let why = commands::refused(&model, LOGIN).unwrap();
    assert!(why.starts_with("/move is not used here."), "{why}");

    // The answer to a question may look like one, and none is offered for it
    // but the app's own.
    let is_own = |of: &Offer| of.kind == commands::Kind::App;
    assert!(commands::of(&model, LIMITS).iter().all(is_own));
    let sent = say_to(&mut model, LIMITS, "/etc/hosts");
    assert!(matches!(orders(&sent)[..], [Command::Reply { .. }]));
}

#[test]
fn the_apps_own_come_first_and_then_what_the_agent_knows_in_that_folder() {
    let mut model = known();
    let of = |model: &Model, thread| names(commands::of(model, thread));
    let own = [
        "new",
        "model",
        "effort",
        "permission",
        "skill",
        "attach",
        "stop",
        "btw",
    ];
    let theirs = ["compact", "skill:greet", "skill:tidy"];
    assert_eq!(of(&model, LOGIN), [&own[..], &theirs[..]].concat());
    // By its other name only for who types that.
    threads(&mut model, ThreadMessage::DraftChanged(LOGIN, "/cl".into()));
    assert_eq!(of(&model, LOGIN)[..2], ["new", "clear"]);
    // Those of another folder, at rest.
    let other = ["new", "model", "effort", "permission", "attach", "btw"];
    assert_eq!(of(&model, ThreadId(10)), other);

    let efforts = commands::choices(&model, LOGIN, "effort");
    assert_eq!(efforts[2].about.as_str(), "Medium, in use");
    assert_eq!(names(efforts), ["off", "low", "medium", "high"]);
    assert!(commands::choices(&model, LOGIN, "new").is_empty());
}

#[test]
fn a_folder_is_asked_for_its_commands_once_and_again_where_that_failed() {
    let mut model = known();
    let mut tell = |message| update(&mut model, 0, Message::Commands(message)).effects;
    assert!(tell(CommandMessage::Wanted(RESTING)).is_empty(), "known");
    let other = ThreadId(10);
    let project = ProjectId(2);
    let asks = [Effect::AskCommands(project, Agent::Omp)];
    assert_eq!(tell(CommandMessage::Wanted(other)), asks);
    assert!(tell(CommandMessage::Wanted(other)).is_empty());
    tell(CommandMessage::Told(project, Agent::Omp, Err(None)));
    assert_eq!(tell(CommandMessage::Wanted(other)), asks);
    let told = Ok(Slashes::default());
    tell(CommandMessage::Told(project, Agent::Omp, told));
    assert!(tell(CommandMessage::Wanted(other)).is_empty());
}

#[test]
fn a_command_is_told_as_it_was_typed_after_a_restart_too() {
    let mut model = model();
    say_to(&mut model, RESTING, "/review");
    let at = 5_000;
    let done = [
        Event::Reworded { at },
        Event::TurnEnded(TurnOutcome::Finished),
    ];
    report(&mut model, RESTING, done);
    report(&mut model, RESTING, [Event::SessionNamed("s-1".into())]);

    // The next run began a second later.
    let kept = serde_json::to_string(&model.work(1_000_000)).unwrap();
    let work: Work = serde_json::from_str(&kept).unwrap();
    let mut model = Model::new(Settings::default(), &work, 1_001_000, None);
    threads(&mut model, ThreadMessage::Shown(RESTING));
    let past = vec![Past::Prompt {
        at: at - 1_000,
        text: "## Code Review Request".into(),
    }];
    report(&mut model, RESTING, [Event::Remembered(Ok(past))]);
    let (_, first) = model.threads[&RESTING].conversation.iter().next().unwrap();
    let EntryKind::User { text, .. } = &first.kind else {
        panic!("what was typed");
    };
    assert_eq!(text.as_str(), "/review");
}

#[test]
fn a_message_that_begins_like_a_command_is_not_lost() {
    let mut model = known();
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let setup = model.threads[&LOGIN].desk.setup.clone();
    for text in [
        "/permission denied when I run the tests, look into it",
        "/effort high is too slow for this",
        "/effort high\nand look again",
        "/model the orders table with a row a day",
        "/model opus\n\nMore of it",
        "/skill issues are what we have here",
        "/stop and use the other file",
        "/attach the log",
    ] {
        let sent = say_to(&mut model, LOGIN, text);
        assert_eq!(prompts(&sent), [text]);
        report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    }
    assert_eq!(model.threads[&LOGIN].desk.setup, setup);

    // A few words are looked for in the panel, and stay to be sent.
    let models = Effect::OpenSetup(LOGIN, Choice::Model);
    let efforts = Effect::OpenSetup(LOGIN, Choice::Effort);
    let menu = Effect::OpenPermissions(LOGIN);
    for (text, stays, opens) in [
        ("/model none", "none", &models),
        // Several are of that provider.
        ("/model anthropic", "anthropic", &models),
        ("/effort max", "max", &efforts),
        ("/permission denied here now", "denied here now", &menu),
    ] {
        let sent = say_to(&mut model, LOGIN, text);
        assert!(sent.effects.contains(opens), "{text}");
        assert!(prompts(&sent).is_empty(), "{text}");
        assert_eq!(typed(&model, LOGIN), stays);
    }
    // What a press runs leaves what is typed besides it.
    threads(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "/etc/hosts".into()),
    );
    let run = CommandMessage::Run(LOGIN, "effort".into(), "low".into());
    update(&mut model, 0, Message::Commands(run));
    assert_eq!(typed(&model, LOGIN), "/etc/hosts");
}

#[test]
fn what_harms_is_refused_wherever_it_stands() {
    // Before any agent told of the folder.
    let mut model = model();
    let resting = RESTING;
    for text in [
        "/move /tmp",
        "/move:/tmp",
        "  /cd /tmp",
        "/session:info",
        "/new /move /tmp",
    ] {
        let sent = say_to(&mut model, resting, text);
        assert!(orders(&sent).is_empty(), "{text}");
        assert!(!model.can_send(resting), "{text}");
        assert!(commands::refused(&model, resting).is_some(), "{text}");
        assert_eq!(typed(&model, resting), text);
    }
    // What follows /new is as if it were typed in the new one.
    windows(&mut model, WindowMessage::Show(MAIN, tab(resting)));
    let sent = say_to(&mut model, resting, "/new /effort high");
    assert!(prompts(&sent).is_empty());
    let new = select::current(&model, MAIN).unwrap();
    assert_eq!(model.threads[&new].desk.setup.effort, Effort::High);
}

#[test]
fn a_command_ends_at_a_colon_and_begins_after_white_space() {
    let mut model = known();
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    say_to(&mut model, LOGIN, "/effort:high");
    assert_eq!(model.threads[&LOGIN].desk.setup.effort, Effort::High);
    let sent = say_to(&mut model, LOGIN, " \n /compact the end");
    assert_eq!(prompts(&sent), ["/compact the end"]);
}

#[test]
fn a_thread_is_called_after_what_it_is_about() {
    let printed = || Event::Printed("Context window".into());
    let ended = || Event::TurnEnded(TurnOutcome::Finished);
    let title = |model: &Model, id: ThreadId| model.threads[&id].title.to_string();
    let empty = |model: &mut Model| {
        windows(model, WindowMessage::Show(MAIN, tab(RESTING)));
        say_to(model, RESTING, "/new");
        select::current(model, MAIN).unwrap()
    };
    // A command that only prints is not it.
    let mut model = known();
    let new = empty(&mut model);
    say_to(&mut model, new, "/context");
    report(&mut model, new, [printed(), ended()]);
    assert_eq!(title(&model, new), UNTITLED);
    say_to(&mut model, new, "Fix the login");
    assert_eq!(title(&model, new), "Fix the login");

    // One that prints and then works is.
    let new = empty(&mut model);
    say_to(&mut model, new, "/force:bash Run the tests");
    let works = [printed(), Event::TextChunk("They pass.".into()), ended()];
    report(&mut model, new, works);
    assert_eq!(title(&model, new), "/force:bash Run the tests");

    // Nor does one lose the name it has, whose past could not be read.
    let thread = model.threads.get_mut(&RESTING).unwrap();
    let mut lost = Thread::new(RESTING, thread.desk.clone(), 0);
    lost.title = "Flaky checkout test".into();
    *thread = lost;
    say_to(&mut model, RESTING, "/context");
    report(&mut model, RESTING, [printed(), ended()]);
    assert_eq!(title(&model, RESTING), "Flaky checkout test");
}

#[test]
fn what_a_thread_waits_for_is_told_in_a_line() {
    let mut model = model();
    let question = Question {
        request: RequestId(9_000),
        text: "Approve the plan?\n\n# Create it\n1. Look".into(),
        choices: Vec::new(),
        many: false,
    };
    report(&mut model, LOGIN, [Event::QuestionAsked(question)]);
    assert_eq!(model.threads[&LOGIN].doing.as_str(), "Approve the plan?");
}
