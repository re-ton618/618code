//! The run button: giving a folder its command, and starting and ending it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nsh_testing::{Headless, MemoryStorage};

use super::{SOON, gone, seconds, start_on};
use crate::storage::WORK_KEY;
use crate::terminals::Foreground;
use crate::testing::Fake;

const ASKS: &str = "label:Give a command to run";
const FIELD: &str = "label:Run command";
const RUN: &str = "label:Run >> nth=0";
const STOP: &str = "label:Stop it";
/// Bash as it is ready, and as a command begins and ended.
const READY: &[u8] = b"\x1b]133;D;0\x07$ \x1b[?2004h";
const BEGAN: &[u8] = b"cargo run\r\n\x1b[?2004l\x1b]133;C\x07";
const FAILED: &[u8] = b"\x1b]133;D;101\x07$ \x1b[?2004h";

fn given(storage: &Arc<MemoryStorage>) -> (Headless, Arc<Fake>) {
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
    app.run_for(Duration::from_millis(50)).unwrap();
    assert_eq!(shell.typed(), "cargo run\r");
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
fn a_shell_that_shows_nothing_gets_the_command_as_it_is_quiet() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.output.put(b"Welcome\r\n");
    app.run_for(Duration::from_millis(300)).unwrap();
    assert_eq!(shell.typed(), "");
    app.run_for(Duration::from_millis(700)).unwrap();
    assert_eq!(shell.typed(), "cargo run\r");
}

#[test]
fn the_next_run_waits_for_the_last_to_be_gone() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let shell = fake.shell(0);
    shell.slow.store(true, Ordering::Relaxed);
    *shell.foreground.lock().unwrap() = Foreground::Program(None);
    app.press(STOP).unwrap();
    app.wait_for(RUN).unwrap();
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
