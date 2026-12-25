//! What the user is asked of a folder that brings code of its own.

use super::*;
use crate::agent::{Brought, Command, Decision, RequestId, Slashes, Trust};
use crate::model::aim;
use crate::model::commands::{self, Message as CommandMessage};
use crate::model::projects::Message as ProjectMessage;
use crate::model::side_questions;
use crate::model::thread::Known;

fn brought(mark: &str) -> Brought {
    Brought {
        files: ".omp/extensions/a.ts (extension)".into(),
        mark: mark.to_owned().into(),
        why: "It runs.".into(),
    }
}

fn decide(model: &mut Model, thread: ThreadId, decision: Decision) -> Vec<Effect> {
    let decided = ThreadMessage::Decided {
        thread,
        request: RequestId::FOLDER,
        decision,
    };
    threads(model, decided).effects
}

fn trust(model: &Model, thread: ThreadId) -> Option<Trust> {
    let project = model.threads[&thread].desk.project;
    model.project(project).unwrap().trust.clone()
}

#[test]
fn a_turn_waits_for_it_as_for_any_approval() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::Brings(brought("a"))]);
    assert_eq!(model.threads[&LOGIN].status, Status::AwaitsApproval);
    let count = model.threads[&LOGIN].conversation.len();
    // Told again with something else that waits.
    report(&mut model, LOGIN, [Event::Brings(brought("a"))]);
    assert_eq!(model.threads[&LOGIN].conversation.len(), count);
    let effects = decide(&mut model, LOGIN, Decision::Deny);
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    let answer = Trust {
        runs: false,
        mark: "a".to_owned(),
    };
    assert_eq!(trust(&model, LOGIN), Some(answer.clone()));
    let told = threads::order(LOGIN, Command::Trust(answer));
    assert!(effects.contains(&told) && effects.contains(&Effect::SaveWork));
    // It is kept, and what an earlier version kept has none.
    let mut kept = serde_json::to_value(model.work(0)).unwrap();
    let read = |kept: &serde_json::Value| -> Vec<_> {
        let work: crate::model::saved::Work = serde_json::from_value(kept.clone()).unwrap();
        work.projects().into_iter().map(|of| of.trust).collect()
    };
    assert!(read(&kept).contains(&trust(&model, LOGIN)));
    for project in kept["projects"].as_array_mut().unwrap() {
        project.as_object_mut().unwrap().remove("trust");
    }
    assert!(read(&kept).iter().all(Option::is_none));
}

#[test]
fn no_text_answers_it() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::Brings(brought("a"))]);
    threads(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "Let it run".into()),
    );
    assert!(model.threads[&LOGIN].asks().is_none());
    assert_eq!(aim::line(&model, LOGIN), None);
    let sent = threads(&mut model, ThreadMessage::Sent(LOGIN));
    let answers = |of: &&Command| {
        matches!(
            of,
            Command::Reply { .. } | Command::Decide { .. } | Command::Trust(_)
        )
    };
    assert_eq!(orders(&sent).iter().filter(|of| answers(of)).count(), 0);
    assert!(model.threads[&LOGIN].desk.draft.is_empty(), "it went on");
    assert_eq!(model.threads[&LOGIN].status, Status::AwaitsApproval);
    assert_eq!(trust(&model, LOGIN), None);
}

#[test]
fn one_answer_is_for_all_that_work_in_the_folder() {
    let mut model = model();
    let project = model.threads[&LOGIN].desk.project;
    let another = model
        .threads
        .values()
        .find(|of| of.desk.project == project && of.id != LOGIN && of.parent.is_none());
    let another = another.unwrap().id;
    model.threads.get_mut(&another).unwrap().status = Status::Idle;
    report(&mut model, LOGIN, [Event::Brings(brought("a"))]);
    // This one is only looked at: it has no turn to wait.
    report(&mut model, another, [Event::Brings(brought("a"))]);
    assert_eq!(model.threads[&another].status, Status::Idle);
    assert!(model.threads[&another].of_folder.is_some());
    let effects = decide(&mut model, another, Decision::AllowOnce);
    assert!(model.threads[&another].of_folder.is_none());
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    let told = effects.iter().filter(|of| {
        matches!(of, Effect::Order(Order { command: Command::Trust(trust), .. }) if trust.runs)
    });
    assert!(told.count() >= 2);
    // An answer to what is asked no more is none.
    assert!(decide(&mut model, another, Decision::Deny).is_empty());
    assert!(trust(&model, LOGIN).unwrap().runs);
}

#[test]
fn a_question_on_the_side_says_what_it_waits_for() {
    let mut model = model();
    say_to(&mut model, RESTING, "/btw Why?");
    let side = side_questions::of(&model, RESTING).unwrap();
    // What was asked before is told first.
    report(&mut model, RESTING, [Event::Brings(brought("a"))]);
    assert_eq!(model.threads[&side].status, Status::AwaitsApproval);
    assert!(model.threads[&RESTING].of_folder.is_some());
    decide(&mut model, side, Decision::AllowOnce);
    assert!(model.threads[&RESTING].of_folder.is_none());
    let told = Event::Side(Box::new(Event::Remembered(Ok(Vec::new()))));
    report(&mut model, RESTING, [told]);
    assert_eq!(model.threads[&side].status, Status::Running);
    // It may be asked in the middle of one as well.
    report(&mut model, RESTING, [Event::Brings(brought("b"))]);
    assert_eq!(model.threads[&side].status, Status::AwaitsApproval);
    decide(&mut model, RESTING, Decision::Deny);
    assert_eq!(model.threads[&side].status, Status::Running);
}

#[test]
fn a_message_behind_what_is_still_to_be_read_needs_the_user() {
    let mut model = model();
    model.threads.get_mut(&RESTING).unwrap().known = Known::Reading;
    report(&mut model, RESTING, [Event::Brings(brought("a"))]);
    assert_eq!(model.threads[&RESTING].status, Status::Idle);
    let before = model.threads[&RESTING].conversation.len();
    say_to(&mut model, RESTING, "Go on");
    assert_eq!(model.threads[&RESTING].status, Status::AwaitsApproval);
    // Told again with it, or as another.
    report(&mut model, RESTING, [Event::Brings(brought("a"))]);
    report(&mut model, RESTING, [Event::Brings(brought("b"))]);
    assert_eq!(model.threads[&RESTING].status, Status::AwaitsApproval);
    assert_eq!(model.threads[&RESTING].conversation.len(), before + 1);
    // Stopped, it is not sent, and what is to be read still waits.
    threads(&mut model, ThreadMessage::Stopped(RESTING));
    let thread = &model.threads[&RESTING];
    assert_eq!(
        (thread.status, thread.conversation.len()),
        (Status::Idle, before)
    );
    assert_eq!(thread.desk.draft.text, "Go on");
    threads(&mut model, ThreadMessage::Sent(RESTING));
    decide(&mut model, RESTING, Decision::AllowOnce);
    let thread = &model.threads[&RESTING];
    assert_eq!(
        (thread.status, thread.conversation.len()),
        (Status::Idle, before)
    );
    assert_eq!(trust(&model, RESTING).unwrap().mark, "b");
    let told = Event::Remembered(Ok(Vec::new()));
    let sent = report(&mut model, RESTING, [told]);
    assert!(matches!(orders(&sent)[..], [Command::Prompt { .. }]));
}

#[test]
fn the_menu_leads_to_the_question_and_does_not_ask_it() {
    let mut model = model();
    let (project, agent) = {
        let desk = &model.threads[&RESTING].desk;
        (desk.project, desk.setup.agent)
    };
    let tell = |model: &mut Model, message| update(model, 0, Message::Commands(message)).effects;
    let has = |model: &Model| {
        let all = commands::of(model, RESTING);
        all.iter().any(|of| of.name == "code")
    };
    let held = Err(Some(brought("a")));
    tell(&mut model, CommandMessage::Told(project, agent, held));
    assert!(has(&model) && model.threads[&RESTING].of_folder.is_none());
    let run = CommandMessage::Run(RESTING, "code".into(), "".into());
    tell(&mut model, run);
    assert!(model.threads[&RESTING].of_folder.is_some());
    decide(&mut model, RESTING, Decision::AllowOnce);
    assert!(!has(&model));
    // They are asked for anew.
    let wanted = tell(&mut model, CommandMessage::Wanted(RESTING));
    assert_eq!(wanted, [Effect::AskCommands(project, agent)]);
    let told = CommandMessage::Told(project, agent, Ok(Slashes::default()));
    tell(&mut model, told);
    // What was said can be taken back.
    let again = Message::Projects(ProjectMessage::AskAgain(project));
    assert_eq!(update(&mut model, 0, again).effects, [Effect::SaveWork]);
    assert_eq!(trust(&model, RESTING), None);
    let wanted = tell(&mut model, CommandMessage::Wanted(RESTING));
    assert_eq!(wanted, [Effect::AskCommands(project, agent)]);
}
