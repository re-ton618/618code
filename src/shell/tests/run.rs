//! The run button: giving a folder its command, and starting and ending it.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nsh_core::PasteEvent;
use nsh_testing::{Headless, MemoryStorage};

use super::{SOON, gone, seconds, start_on};
use crate::storage::WORK_KEY;
use crate::terminals::Foreground;
use crate::testing::{Fake, FakeShell};

const ASKS: &str = "label:Give a command to run";
const FIELD: &str = "label:Run command";
pub(super) const RUN: &str = "label:Run >> nth=0";
pub(super) const STOP: &str = "label:Stop it";
const NOT_READY: &str = "text:The shell is not ready for cargo run yet. Its terminal shows why.\n\
                         Stop it \u{b7} harbor";
/// Bash as it is ready, and as a command begins and ended.
const READY: &[u8] = b"\x1b]133;D;0\x07$ \x1b[?2004h";
const BEGAN: &[u8] = b"cargo run\r\n\x1b[?2004l\x1b]133;C\x07";
/// Two presses that far apart are two.
const APART: Duration = Duration::from_millis(600);
const ENDED: &[u8] = b"\x1b]133;D;0\x07$ \x1b[?2004h";
const FAILED: &[u8] = b"\x1b]133;D;101\x07$ \x1b[?2004h";

pub(super) fn given(storage: &Arc<MemoryStorage>) -> (Headless, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    app.press(ASKS).unwrap();
    app.wait_for(FIELD).unwrap();
    app.type_text(FIELD, "cargo run").unwrap();
    app.press_key("enter").unwrap();
    gone(&mut app, FIELD);
    app.wait_for(RUN).unwrap();
    seconds(&mut app, 1);
    (app, fake)
}

#[test]
fn a_command_is_given_kept_and_typed_into_a_shell_only_on_a_press() {
    let storage = MemoryStorage::new(None);
    let (mut app, fake) = given(&storage);
    assert!(storage.entries()[WORK_KEY].contains(r#""command":"cargo run""#));
    assert!(fake.shells.lock().unwrap().is_empty());

    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    assert_eq!(shell.folder, "/nowhere/harbor");
    // It waits for the shell, and types it once.
    assert_eq!(shell.typed(), "");
    shell.output.put(READY);
    is_typed(&mut app, &shell);
    seconds(&mut app, 8);
    assert_eq!(shell.typed(), "");

    // A loop of the shell's own is nothing the system tells of.
    shell.output.put(BEGAN);
    seconds(&mut app, 4);
    assert!(app.screen().count(STOP).unwrap() == 1);
    shell.output.put(FAILED);
    app.wait_for(RUN).unwrap();
    app.hover(RUN).unwrap();
    app.wait_for("text:cargo run failed with code 101\nRun it again \u{b7} harbor")
        .unwrap();
}

#[test]
fn a_shell_that_tells_nothing_gets_the_command_as_it_is_quiet() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    *fake.shell_name.lock().unwrap() = "dash";
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    seconds(&mut app, 8);
    assert_eq!(shell.typed(), "");
    shell.output.put(b"$ ");
    app.run_for(Duration::from_millis(300)).unwrap();
    assert_eq!(shell.typed(), "");
    is_typed(&mut app, &shell);
    seconds(&mut app, 1);
    // Too fast to be seen, and nobody tells whether it failed.
    shell.output.put(b"cargo run\r\n$ ");
    app.wait_for(RUN).unwrap();
}

#[test]
fn the_next_run_waits_for_the_last_to_be_gone() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.slow.store(true, Ordering::Relaxed);
    *shell.foreground.lock().unwrap() = Foreground::Program(None);
    seconds(&mut app, 1);
    app.press(STOP).unwrap();
    app.wait_for(RUN).unwrap();
    app.run_for(APART).unwrap();
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    assert!(!shell.ended());
    assert_eq!(fake.shells.lock().unwrap().len(), 1);
    // It takes its time on a clock that no test moves.
    let began = Instant::now();
    while !shell.ended() && began.elapsed() < 10 * SOON {
        std::thread::sleep(Duration::from_millis(5));
    }
    let begins = || fake.shells.lock().unwrap().len() == 2;
    app.wait_until("it begins", SOON, |_| begins()).unwrap();
}

#[test]
fn what_a_run_leaves_as_its_shell_goes_ends_too() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.output.end(0);
    app.wait_for(RUN).unwrap();
    app.wait_until("it ends", SOON, |_| shell.ended()).unwrap();
}

/// One whose command was started, in a shell that wrote nothing yet.
fn started() -> (Headless, Arc<Fake>) {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    app.run_for(APART).unwrap();
    (app, fake)
}

/// One whose command ended well.
fn over() -> (Headless, Arc<Fake>) {
    let (mut app, fake) = started();
    let shell = fake.shell(0);
    shell.output.put(READY);
    is_typed(&mut app, &shell);
    shell.output.put(BEGAN);
    seconds(&mut app, 2);
    shell.output.put(ENDED);
    app.wait_for(RUN).unwrap();
    (app, fake)
}

fn is_typed(app: &mut Headless, shell: &FakeShell) {
    let typed = RefCell::new(String::new());
    app.wait_until("it is typed", 2 * SOON, |_| {
        typed.borrow_mut().push_str(&shell.typed());
        *typed.borrow() == "cargo run\r"
    })
    .unwrap();
}

#[test]
fn a_question_the_shell_asks_as_it_starts_is_not_answered_with_the_command() {
    // One of bash's own, and one that is asked with an editor of lines.
    for asks in ["Install it now? [Y/n] ", "\x1b[?2004hInstall? "] {
        let (mut app, fake) = started();
        let shell = fake.shell(0);
        shell.output.put(asks.as_bytes());
        seconds(&mut app, 12);
        assert_eq!(shell.typed(), "", "{asks:?}");
        app.hover(STOP).unwrap();
        app.wait_for(NOT_READY).unwrap();
        // The user answered it in the terminal.
        shell.output.put(b"n\r\n\x1b[?2004l");
        shell.output.put(READY);
        is_typed(&mut app, &shell);
    }
}

#[test]
fn a_shell_whose_editor_does_not_show_is_ready_once_it_is_quiet_at_its_prompt() {
    let (mut app, fake) = started();
    let shell = fake.shell(0);
    shell.output.put(b"\x1b]133;D;0\x07$ ");
    app.run_for(Duration::from_millis(300)).unwrap();
    assert_eq!(shell.typed(), "");
    is_typed(&mut app, &shell);
}

#[test]
fn a_run_is_not_over_before_its_command_was_typed_and_a_press_cancels_it() {
    let (mut app, fake) = started();
    let shell = fake.shell(0);
    shell.output.put(b"Loading...\r\n");
    for _ in 0..6 {
        seconds(&mut app, 1);
        assert_eq!(app.screen().count(STOP).unwrap(), 1);
    }
    app.press(STOP).unwrap();
    app.wait_for(RUN).unwrap();
    app.wait_until("it ends", SOON, |_| shell.ended()).unwrap();
    assert_eq!(shell.typed(), "");
    seconds(&mut app, 3);
    assert_eq!(fake.shells.lock().unwrap().len(), 1);
}

#[test]
fn what_the_user_does_in_the_terminal_after_the_run_is_not_the_run() {
    let (mut app, fake) = over();
    let shell = fake.shell(0);
    shell
        .output
        .put(b"grep x y\r\n\x1b]133;C\x07\x1b]133;D;1\x07$ ");
    seconds(&mut app, 3);
    app.hover(RUN).unwrap();
    app.wait_for("text:cargo run ended\nRun it again \u{b7} harbor")
        .unwrap();
    *shell.foreground.lock().unwrap() = Foreground::Program(Some("vim".to_owned()));
    shell.output.put(b"vim\r\n\x1b]133;C\x07");
    seconds(&mut app, 3);

    // It is ended only when asked twice.
    app.press(RUN).unwrap();
    app.wait_for("text:End?").unwrap();
    seconds(&mut app, 1);
    assert!(!shell.ended());
    app.hover("label:File").unwrap();
    gone(&mut app, "text:End?");
    app.press(RUN).unwrap();
    app.wait_for("text:End?").unwrap();
    app.run_for(APART).unwrap();
    app.press(RUN).unwrap();
    app.wait_until("it ends", SOON, |_| shell.ended()).unwrap();
    app.wait_for(STOP).unwrap();
    assert_eq!(fake.shells.lock().unwrap().len(), 2);
}

#[test]
fn a_run_goes_on_for_as_long_as_what_it_left_behind() {
    let (mut app, fake) = started();
    let shell = fake.shell(0);
    let jobs = |are: &[u32]| *shell.jobs.lock().unwrap() = are.to_vec();
    // The shell's own files had left one.
    jobs(&[3]);
    shell.output.put(READY);
    is_typed(&mut app, &shell);
    shell.output.put(BEGAN);
    seconds(&mut app, 2);
    jobs(&[3, 7, 8]);
    shell.output.put(ENDED);
    seconds(&mut app, 3);
    assert_eq!(app.screen().count(STOP).unwrap(), 1);
    // One of its two ends, and the user begins another.
    jobs(&[3, 8, 9]);
    seconds(&mut app, 3);
    assert_eq!(app.screen().count(STOP).unwrap(), 1);
    jobs(&[3, 9]);
    app.wait_for(RUN).unwrap();
}

#[test]
fn a_second_press_at_once_is_passed_over() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.press(STOP).unwrap();
    seconds(&mut app, 1);
    assert!(!fake.shell(0).ended());
    app.press(STOP).unwrap();
    app.press(RUN).unwrap();
    seconds(&mut app, 2);
    assert_eq!(fake.shells.lock().unwrap().len(), 1);
    assert_eq!(app.screen().count(STOP).unwrap(), 0);
}

#[test]
fn a_command_of_several_lines_is_refused() {
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), Arc::default(), false);
    app.press(ASKS).unwrap();
    app.wait_for(FIELD).unwrap();
    let pasted = PasteEvent::new("rm -rf dist\ncp -r src dist");
    app.paste(FIELD, &pasted).unwrap();
    app.wait_for("text:One line only. A script can do the rest.")
        .unwrap();
    app.press("label:Save").unwrap();
    seconds(&mut app, 1);
    assert_eq!(app.screen().count(FIELD).unwrap(), 1);
    let kept = storage.entries().get(WORK_KEY).cloned();
    assert!(!kept.unwrap_or_default().contains("rm -rf"));

    // One is taken, with the end of its line.
    app.paste(FIELD, &PasteEvent::new("npm start\n")).unwrap();
    app.press("label:Save").unwrap();
    gone(&mut app, FIELD);
    seconds(&mut app, 1);
    assert!(storage.entries()[WORK_KEY].contains(r#""command":"npm start""#));
}

#[test]
fn a_command_the_shell_does_not_take_has_failed() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    *fake.shell_name.lock().unwrap() = "fish";
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.output.put(READY);
    is_typed(&mut app, &shell);
    // It tells of no command that began, and none that ended.
    shell
        .output
        .put(b"cargo run\r\nfish: Unexpected ')'\r\n$ \x1b[?2004h");
    app.wait_for(RUN).unwrap();
    app.hover(RUN).unwrap();
    let says = "text:The shell did not take it. Its terminal shows why.\n\
                Run it again \u{b7} harbor";
    app.wait_for(says).unwrap();
}

#[test]
fn a_command_that_edits_lines_itself_was_taken() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    // It does not tell that a command begins.
    *fake.shell_name.lock().unwrap() = "zsh";
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.output.put(READY);
    is_typed(&mut app, &shell);
    *shell.foreground.lock().unwrap() = Foreground::Program(Some("python3".to_owned()));
    shell.output.put(b"cargo run\r\n\x1b[?2004l>>> \x1b[?2004h");
    seconds(&mut app, 5);
    assert_eq!(app.screen().count(STOP).unwrap(), 1);
}
