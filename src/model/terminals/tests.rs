use super::*;
use crate::model::projects::Message as ProjectMessage;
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

fn show(model: &mut Model, thread: u32) {
    let shown = WindowMessage::Show(HERE, Kind::Thread(ThreadId(thread)));
    update(model, 0, ModelMessage::Windows(shown));
}

/// `count` terminals of the first thread's folder, the last one shown.
fn with(count: u32) -> Model {
    let mut model = crate::testing::world();
    for id in 0..count {
        send(&mut model, Message::Wanted(HERE));
        send(&mut model, Message::Started(TerminalId(id), "bash".into()));
    }
    model
}

fn runs(model: &mut Model, id: u32, line: &str) {
    let program = Foreground::Program(Some(line.to_owned()));
    send(model, Message::Looked(vec![(TerminalId(id), program)]));
}

fn shows(model: &Model) -> Option<u32> {
    shown(model, HERE).map(|id| id.0)
}

#[test]
fn a_press_starts_one_hides_it_and_shows_the_same_again() {
    let mut model = crate::testing::world();
    assert_eq!(
        send(&mut model, Message::Toggled(HERE)),
        [
            Effect::EnterTerminal(HERE),
            Effect::StartTerminal(TerminalId(0), "/nowhere/harbor".into()),
        ]
    );
    let hidden = send(&mut model, Message::Toggled(HERE));
    assert_eq!(hidden, [Effect::LeaveTerminal(HERE)]);
    assert_eq!(shows(&model), None);
    let shown = send(&mut model, Message::Toggled(HERE));
    assert_eq!(shown, [Effect::EnterTerminal(HERE)]);
    assert_eq!(all(&model), [TerminalId(0)]);
}

#[test]
fn the_one_looked_at_last_shows_first_of_the_threads_own_folder() {
    let mut model = with(2);
    send(&mut model, Message::Picked(HERE, TerminalId(0)));
    send(&mut model, Message::Hidden(HERE));
    // Without one of its own folder, another's.
    show(&mut model, 2);
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(shows(&model), Some(0));
    // The third is of the second thread's.
    send(&mut model, Message::Wanted(HERE));
    assert_eq!(model.terminals.get(TerminalId(2)).unwrap().project, PLAYER);
    send(&mut model, Message::Hidden(HERE));
    show(&mut model, 1);
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(shows(&model), Some(0));
    assert_eq!(line(&model, TerminalId(0)).folder, "harbor");
}

#[test]
fn one_that_runs_something_ends_only_when_asked_twice() {
    let mut model = with(2);
    let end = |id| Message::Ends(TerminalId(id));
    let ends = |id| Effect::EndTerminal(TerminalId(id));
    // One at rest does at once, and the other shows.
    let looks = Effect::LookBeforeEnd(TerminalId(1));
    assert_eq!(send(&mut model, end(1)), [looks]);
    let looked = |id, is| Message::LookedToEnd(TerminalId(id), is);
    assert_eq!(send(&mut model, looked(1, Foreground::Shell)), [ends(1)]);
    assert_eq!(shows(&model), Some(0));

    runs(&mut model, 0, "cargo run");
    assert_eq!(send(&mut model, end(0)), []);
    assert!(line(&model, TerminalId(0)).asked);
    // What the terminals tell meanwhile changes nothing, the user does.
    send(&mut model, Message::Settled(TerminalId(0)));
    assert!(line(&model, TerminalId(0)).asked);
    send(&mut model, Message::Kept);
    assert_eq!(send(&mut model, end(0)), []);
    // What was not known yet asks too.
    send(&mut model, Message::Kept);
    let rest = vec![(TerminalId(0), Foreground::Shell)];
    send(&mut model, Message::Looked(rest));
    send(&mut model, end(0));
    let behind = Foreground::Behind(None);
    assert_eq!(send(&mut model, looked(0, behind)), []);
    assert!(line(&model, TerminalId(0)).asked);
    let both = [ends(0), Effect::LeaveTerminal(HERE)];
    assert_eq!(send(&mut model, end(0)), both);
    assert_eq!(all(&model), []);
}

#[test]
fn a_shell_that_exits_takes_its_terminal_and_the_last_one_the_panel() {
    let mut model = with(3);
    send(&mut model, Message::Gone(TerminalId(1)));
    assert_eq!(shows(&model), Some(2));
    send(&mut model, Message::Gone(TerminalId(2)));
    assert_eq!(shows(&model), Some(0));
    let last = send(&mut model, Message::Gone(TerminalId(0)));
    assert_eq!(last, [Effect::LeaveTerminal(HERE)]);
}

#[test]
fn a_failure_out_of_sight_is_told_until_it_is_looked_at() {
    let mut model = with(1);
    let mark = |model: &Model| overview(model, HERE, false).unwrap();
    let ended = |code| Message::CommandEnded(TerminalId(0), code);
    // The user sees it, or did it.
    send(&mut model, ended(101));
    send(&mut model, Message::Hidden(HERE));
    assert_eq!(mark(&model).0, Mark::Rest);
    runs(&mut model, 0, "cargo run");
    assert_eq!(mark(&model), (Mark::Runs, "cargo run \u{b7} harbor".into()));
    send(&mut model, ended(INTERRUPTED));
    assert_eq!(mark(&model).0, Mark::Runs);

    send(&mut model, ended(101));
    let rest = vec![(TerminalId(0), Foreground::Shell)];
    send(&mut model, Message::Looked(rest));
    let failed = "cargo run failed \u{b7} harbor".into();
    assert_eq!(mark(&model), (Mark::Failed, failed));
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(mark(&model).0, Mark::Rest);
}

#[test]
fn one_that_does_not_start_is_told_of_and_is_not_there() {
    let mut model = crate::testing::world();
    send(&mut model, Message::Toggled(HERE));
    let why: SharedString = "It is not there.".into();
    send(&mut model, Message::Failed(TerminalId(0), why.clone()));
    assert_eq!(shows(&model), None);
    assert_eq!(overview(&model, HERE, false), Some((Mark::Failed, why)));
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(overview(&model, HERE, false).unwrap().0, Mark::Rest);
}

#[test]
fn a_folder_that_is_removed_takes_its_terminals_along() {
    let mut model = with(2);
    send(&mut model, Message::Hidden(HERE));
    model.threads.retain(|_, of| of.desk.project != HARBOR);
    runs(&mut model, 0, "cargo run");
    let removed = ModelMessage::Projects(ProjectMessage::Removed(HARBOR));
    let effects = update(&mut model, 0, removed).effects;
    for id in 0..2 {
        assert!(effects.contains(&Effect::EndTerminal(TerminalId(id))));
    }
    assert_eq!(all(&model), []);
}

#[test]
fn a_terminal_is_in_one_window_at_a_time() {
    let mut model = with(1);
    let moved = WindowMessage::Moved(Kind::Agents, None);
    update(&mut model, 0, ModelMessage::Windows(moved));
    let other = model.windows.others(HERE).next().unwrap().id;
    send(&mut model, Message::Picked(other, TerminalId(0)));
    assert_eq!(
        (shows(&model), shown(&model, other)),
        (None, Some(TerminalId(0)))
    );
    // The window goes, the terminal does not.
    update(
        &mut model,
        0,
        ModelMessage::Windows(WindowMessage::Closed(other)),
    );
    assert_eq!(all(&model), [TerminalId(0)]);
    send(&mut model, Message::Toggled(HERE));
    assert_eq!(shows(&model), Some(0));
}

#[test]
fn a_shell_keeps_the_keys_it_needs() {
    for keys in ["alt+t", "alt+w", "alt+d", "ctrl+w", "ctrl+n"] {
        let keystroke = Keystroke::parse_with(keys, false).unwrap();
        assert!(!takes(Action::CloseTab, keystroke), "{keys}");
    }
    let keystroke = Keystroke::parse_with("ctrl+shift+w", false).unwrap();
    assert!(takes(Action::CloseTab, keystroke) && !takes(Action::Zoom, keystroke));
}

#[test]
fn a_window_that_loses_its_terminal_has_its_keyboard_back() {
    let mut model = with(2);
    let moved = WindowMessage::Moved(Kind::Agents, None);
    update(&mut model, 0, ModelMessage::Windows(moved));
    let other = model.windows.others(HERE).next().unwrap().id;
    // It shows the one that is left, though the first was looked at last.
    send(&mut model, Message::Toggled(other));
    assert_eq!(
        (shows(&model), shown(&model, other)),
        (Some(1), Some(TerminalId(0)))
    );
    // Neither key goes to one the other window shows.
    let effects = model.terminal_key(HERE, Action::NextTab);
    assert_eq!((effects, shows(&model)), (Some(Vec::new()), Some(1)));

    send(&mut model, Message::Hidden(other));
    let taken = send(&mut model, Message::Picked(other, TerminalId(1)));
    let both = [Effect::LeaveTerminal(HERE), Effect::EnterTerminal(other)];
    assert_eq!(taken, both);
    assert_eq!(shows(&model), None);
}

#[test]
fn a_failed_start_hides_nothing_of_the_others_and_passes() {
    let mut model = with(1);
    runs(&mut model, 0, "cargo run");
    send(&mut model, Message::Wanted(HERE));
    send(
        &mut model,
        Message::Failed(TerminalId(1), "It is not there.".into()),
    );
    let (mark, says) = overview(&model, HERE, false).unwrap();
    assert_eq!(mark, Mark::Failed);
    assert_eq!(says, "It is not there.\ncargo run \u{b7} harbor");
    assert_eq!(shows(&model), Some(0));
    // Not by what the terminals tell, but as the user goes on.
    runs(&mut model, 0, "cargo test");
    assert!(trouble(&model).is_some());
    send(&mut model, Message::Hidden(HERE));
    let runs = (Mark::Runs, "cargo test \u{b7} harbor".into());
    assert_eq!(overview(&model, HERE, false), Some(runs));
}

#[test]
fn what_runs_behind_the_shell_counts() {
    let mut model = with(1);
    let behind = Foreground::Behind(Some("npm run dev".to_owned()));
    send(&mut model, Message::Looked(vec![(TerminalId(0), behind)]));
    let told = (Mark::Runs, "npm run dev & \u{b7} harbor".into());
    assert_eq!(overview(&model, HERE, false), Some(told));
    let ends = Message::Ends(TerminalId(0));
    assert_eq!(send(&mut model, ends.clone()), []);
    assert_eq!(
        send(&mut model, ends)[0],
        Effect::EndTerminal(TerminalId(0))
    );
}

#[test]
fn a_title_that_is_not_shown_is_no_news() {
    let mut model = with(1);
    let reach = |model: &mut Model, title: &'static str| {
        let titled = Message::Titled(TerminalId(0), title.into());
        update(model, 0, ModelMessage::Terminals(titled)).reach
    };
    runs(&mut model, 0, "cargo run");
    assert_eq!(reach(&mut model, "one"), Reach::Nothing);
    // Where the system does not tell what runs, it is.
    let unknown = vec![(TerminalId(0), Foreground::Program(None))];
    send(&mut model, Message::Looked(unknown));
    assert_eq!(reach(&mut model, "two"), Reach::Model);
    // Nor is a failure that is told already.
    send(&mut model, Message::Hidden(HERE));
    let ended = || ModelMessage::Terminals(Message::CommandEnded(TerminalId(0), 1));
    assert_eq!(update(&mut model, 0, ended()).reach, Reach::Model);
    assert_eq!(update(&mut model, 0, ended()).reach, Reach::Nothing);
}
