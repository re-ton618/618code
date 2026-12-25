use super::*;
use crate::model::projects::Message as ProjectMessage;
use crate::model::saved::Work;
use crate::model::settings::Settings;
use crate::model::tabs::Kind;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message as ModelMessage, ThreadId, update};

const HERE: WindowId = WindowId::MAIN;
/// The folder of the first thread of the test world, and of its second.
const HARBOR: ProjectId = ProjectId(0);
const PLAYER: ProjectId = ProjectId(1);

fn send(model: &mut Model, message: Message) -> Vec<Effect> {
    update(model, 0, ModelMessage::Terminals(message)).effects
}

fn give(model: &mut Model, project: ProjectId, command: &str) -> Vec<Effect> {
    let given = ProjectMessage::CommandGiven(project, command.to_owned());
    update(model, 0, ModelMessage::Projects(given)).effects
}

fn press(model: &mut Model, project: ProjectId) -> Vec<Effect> {
    send(model, Message::RunPressed(project))
}

/// Both projects with a command.
fn world() -> Model {
    let mut model = crate::testing::world();
    give(&mut model, HARBOR, "cargo run");
    give(&mut model, PLAYER, "npm start");
    model
}

fn starts(id: u32, folder: &str, command: &str) -> Effect {
    let folder = format!("/nowhere/{folder}");
    Effect::StartRun(
        TerminalId(id),
        folder.into(),
        SharedString::from(command.to_owned()),
    )
}

fn ends(id: u32) -> Effect {
    Effect::EndTerminal(TerminalId(id))
}

fn looked(model: &mut Model, id: u32, is: Foreground) {
    send(model, Message::Looked(vec![(TerminalId(id), is)]));
}

fn program() -> Foreground {
    Foreground::Program(Some("target/debug/harbor".to_owned()))
}

fn ended(model: &mut Model, id: u32, code: i32) {
    send(model, Message::CommandEnded(TerminalId(id), code));
}

fn mark(model: &Model) -> Option<Mark> {
    button(model, HERE).unwrap().mark
}

fn says(model: &Model) -> String {
    button(model, HERE).unwrap().says.unwrap().to_string()
}

#[test]
fn only_a_press_starts_a_command_and_the_next_ends_it() {
    let mut model = crate::testing::world();
    assert_eq!(button(&model, HERE).unwrap().says, None);
    assert_eq!(press(&mut model, HARBOR), []);
    // What a shell would take for a key is none.
    let given = give(&mut model, HARBOR, "  cargo\trun\n");
    assert_eq!(given, [Effect::SaveWork]);
    assert_eq!(says(&model), "Run cargo run \u{b7} harbor");

    let started = press(&mut model, HARBOR);
    assert_eq!(started, [starts(0, "harbor", "cargo run")]);
    // Out of sight, and the same in the other thread of the folder.
    assert_eq!(shown(&model, HERE), None);
    let other = WindowMessage::Show(HERE, Kind::Thread(ThreadId(4)));
    update(&mut model, 0, ModelMessage::Windows(other));
    assert!(button(&model, HERE).unwrap().runs);
    assert_eq!(press(&mut model, HARBOR), [ends(0)]);
    assert_eq!((all(&model), mark(&model)), (vec![], None));
}

#[test]
fn what_is_kept_is_the_command_and_not_that_it_ran() {
    let mut model = world();
    press(&mut model, HARBOR);
    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work: Work = serde_json::from_str(&kept).unwrap();
    let model = Model::new(Settings::default(), &work, 0, None);
    assert_eq!(model.project(HARBOR).unwrap().command, "cargo run");
    assert!(all(&model).is_empty() && model.terminals.runs.is_empty());

    let old = r#"{"projects":[{"id":0,"folder":"/nowhere/harbor"}]}"#;
    let work: Work = serde_json::from_str(old).unwrap();
    let model = Model::new(Settings::default(), &work, 0, None);
    assert_eq!(model.project(HARBOR).unwrap().command, "");
}

#[test]
fn it_is_over_as_nothing_is_left_and_its_code_tells_how() {
    for (code, is) in [
        (0, Mark::Rest),
        (INTERRUPTED, Mark::Rest),
        (101, Mark::Failed),
    ] {
        let mut model = world();
        press(&mut model, HARBOR);
        // Before the command was typed.
        looked(&mut model, 0, Foreground::Shell);
        assert_eq!(mark(&model), Some(Mark::Runs));
        ended(&mut model, 0, code);
        // `server &` goes on behind the shell.
        looked(&mut model, 0, Foreground::Behind(None));
        assert_eq!(mark(&model), Some(Mark::Runs));
        looked(&mut model, 0, Foreground::Shell);
        assert_eq!(mark(&model), Some(is), "{code}");
    }
    // It was looked behind the shell too early.
    let mut model = world();
    press(&mut model, HARBOR);
    ended(&mut model, 0, 0);
    looked(&mut model, 0, Foreground::Shell);
    looked(&mut model, 0, Foreground::Behind(None));
    assert_eq!(mark(&model), Some(Mark::Runs));
    looked(&mut model, 0, Foreground::Shell);
    assert_eq!(mark(&model), Some(Mark::Rest));
}

#[test]
fn a_shell_that_does_not_tell_is_believed_to_be_done_as_it_is_quiet() {
    let mut model = world();
    press(&mut model, HARBOR);
    looked(&mut model, 0, program());
    send(&mut model, Message::Settled(TerminalId(0)));
    assert_eq!(mark(&model), Some(Mark::Runs));
    looked(&mut model, 0, Foreground::Shell);
    assert_eq!(mark(&model), Some(Mark::Rest));
    // It said so later than it was seen.
    ended(&mut model, 0, 2);
    assert_eq!(mark(&model), Some(Mark::Failed));

    // Too fast to be seen.
    press(&mut model, HARBOR);
    looked(&mut model, 1, Foreground::Shell);
    send(&mut model, Message::Settled(TerminalId(1)));
    assert_eq!(mark(&model), Some(Mark::Rest));
}

#[test]
fn the_next_run_takes_the_place_of_the_last_and_shows_where_that_did() {
    let mut model = world();
    press(&mut model, HARBOR);
    press(&mut model, PLAYER);
    ended(&mut model, 0, 101);
    looked(&mut model, 0, Foreground::Shell);
    let failed = button(&model, HERE).unwrap();
    assert!(failed.loud);
    assert_eq!(
        says(&model),
        "cargo run failed with code 101\nRun it again \u{b7} harbor"
    );
    send(&mut model, Message::Picked(HERE, TerminalId(0)));
    let looked_at = button(&model, HERE).unwrap();
    assert_eq!(
        (looked_at.loud, looked_at.mark),
        (false, Some(Mark::Failed))
    );

    let again = press(&mut model, HARBOR);
    assert_eq!(again, [ends(0), starts(2, "harbor", "cargo run")]);
    assert_eq!(all(&model), [TerminalId(2), TerminalId(1)]);
    assert_eq!(shown(&model, HERE), Some(TerminalId(2)));
    // What the one before still tells is not of this one.
    ended(&mut model, 0, 1);
    send(&mut model, Message::Gone(TerminalId(0)));
    send(&mut model, Message::Over(TerminalId(0)));
    assert_eq!(mark(&model), Some(Mark::Runs));
}

#[test]
fn it_begins_again_once_all_of_the_last_is_gone() {
    let mut model = world();
    press(&mut model, HARBOR);
    looked(&mut model, 0, program());
    assert_eq!(press(&mut model, HARBOR), [ends(0)]);
    // It may have its port still.
    assert_eq!(press(&mut model, HARBOR), []);
    assert_eq!(mark(&model), Some(Mark::Runs));
    let over = Message::Over(TerminalId(0));
    let began = send(&mut model, over.clone());
    assert_eq!(began, [starts(1, "harbor", "cargo run")]);

    // Unless it was pressed once more.
    press(&mut model, HARBOR);
    press(&mut model, HARBOR);
    assert_eq!(press(&mut model, HARBOR), []);
    assert_eq!(send(&mut model, Message::Over(TerminalId(1))), []);
    assert_eq!((all(&model), mark(&model)), (vec![], None));
    assert_eq!(press(&mut model, HARBOR).len(), 1);
}

#[test]
fn ended_in_the_panel_or_by_itself_the_button_knows() {
    let mut model = world();
    press(&mut model, HARBOR);
    looked(&mut model, 0, program());
    send(&mut model, Message::Picked(HERE, TerminalId(0)));
    send(&mut model, Message::Ends(TerminalId(0)));
    assert!(line(&model, TerminalId(0)).asked);
    send(&mut model, Message::Ends(TerminalId(0)));
    assert_eq!(mark(&model), None);
    send(&mut model, Message::Over(TerminalId(0)));

    // `exec` leaves no shell to tell.
    press(&mut model, HARBOR);
    send(&mut model, Message::Gone(TerminalId(1)));
    assert_eq!(mark(&model), Some(Mark::Rest));
    send(&mut model, Message::Over(TerminalId(1)));
    press(&mut model, HARBOR);
    let why = "/nowhere/harbor is not there.";
    send(&mut model, Message::Failed(TerminalId(2), why.into()));
    assert_eq!(mark(&model), Some(Mark::Failed));
    assert!(says(&model).starts_with(why));
}

#[test]
fn one_that_runs_can_be_ended_though_its_command_is_another_or_gone() {
    let mut model = world();
    press(&mut model, HARBOR);
    give(&mut model, HARBOR, "");
    assert_eq!(says(&model), "Stop cargo run \u{b7} harbor");
    assert_eq!(press(&mut model, HARBOR), [ends(0)]);
    assert_eq!(button(&model, HERE).unwrap().says, None);
}

#[test]
fn the_terminals_cell_shows_it_where_there_is_no_other() {
    let mut model = world();
    press(&mut model, HARBOR);
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(shown(&model, HERE), Some(TerminalId(0)));
    assert_eq!(line(&model, TerminalId(0)).name, "cargo run");
}

#[test]
fn the_terminals_cell_does_not_repeat_what_the_button_beside_it_tells() {
    let mut model = world();
    press(&mut model, HARBOR);
    looked(&mut model, 0, program());
    let told = |model: &Model, beside| overview(model, HERE, beside).unwrap();
    let runs = (Mark::Runs, "cargo run \u{b7} harbor".into());
    assert_eq!(told(&model, false), runs);
    let only = (Mark::Rest, "Show the terminal of cargo run".into());
    assert_eq!(told(&model, true), only);
    // Of another folder's no button tells here.
    press(&mut model, PLAYER);
    ended(&mut model, 1, 1);
    let failed = (Mark::Failed, "npm start failed \u{b7} 618player".into());
    assert_eq!(told(&model, true), failed);
}

#[test]
fn a_folder_that_is_removed_takes_its_run_along() {
    let mut model = world();
    press(&mut model, HARBOR);
    press(&mut model, HARBOR);
    press(&mut model, HARBOR);
    model.threads.retain(|_, of| of.desk.project != HARBOR);
    let removed = ModelMessage::Projects(ProjectMessage::Removed(HARBOR));
    update(&mut model, 0, removed);
    assert_eq!(send(&mut model, Message::Over(TerminalId(0))), []);
    assert!(model.terminals.runs.is_empty());
}
