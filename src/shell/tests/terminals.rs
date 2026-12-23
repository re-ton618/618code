//! The terminals: what is typed into one, what it shows after it was out of
//! sight, and which keys it gets.

use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};

use super::{SOON, bounds, count, gone, seconds, start_on};
use crate::terminals::Foreground;
use crate::testing::Fake;

const CELL: &str = "label:Terminals";
const HIDES: &str = "label:Hide the terminal";

/// The app, with a terminal shown.
fn shown() -> (Headless, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    app.wait_for(CELL).unwrap();
    assert!(fake.shells.lock().unwrap().is_empty());
    app.press(CELL).unwrap();
    app.wait_for(HIDES).unwrap();
    seconds(&mut app, 1);
    (app, fake)
}

#[test]
fn a_terminal_goes_on_out_of_sight_and_has_it_all_as_it_shows_again() {
    let (mut app, fake) = shown();
    let shell = fake.shell(0);
    assert_eq!(shell.folder, "/nowhere/harbor");
    shell.output.put(b"one\r\n");
    app.wait_for("text:one").unwrap();

    app.press_at(HIDES, point(px(4.0), px(4.0))).unwrap();
    gone(&mut app, "text:one");
    assert!(!shell.ended());
    *shell.foreground.lock().unwrap() = Foreground::Program(Some("cargo run".to_owned()));
    // Asked where the cursor is, it answers though nobody looks.
    shell.output.put(b"two\r\nthree\x1b[6n");
    seconds(&mut app, 2);
    assert_eq!(shell.typed(), "\x1b[3;6R");

    app.press_key("ctrl+`").unwrap();
    for line in ["one", "two", "three"] {
        app.wait_for(&format!("text:{line}")).unwrap();
    }
    app.wait_for("text:cargo run").unwrap();
    assert_eq!(fake.shells.lock().unwrap().len(), 1);
}

#[test]
fn a_terminal_that_runs_something_ends_with_the_second_press() {
    let (mut app, fake) = shown();
    let shell = fake.shell(0);
    *shell.foreground.lock().unwrap() = Foreground::Program(None);
    app.wait_for("text:A program").unwrap();
    app.press("label:End terminal").unwrap();
    app.wait_for("text:End?").unwrap();
    assert!(!shell.ended());
    app.press("label:End terminal").unwrap();
    gone(&mut app, HIDES);
    app.wait_until("it ends", SOON, |_| shell.ended()).unwrap();
}

#[test]
fn the_shell_gets_the_keys_that_are_the_apps_elsewhere() {
    let (mut app, fake) = shown();
    let shell = fake.shell(0);
    let tabs = count(&app, "role:tab");
    for (keys, sends) in [
        ("ctrl+c", "\x03"),
        ("ctrl+l", "\x0c"),
        ("ctrl+n", "\x0e"),
        ("ctrl+f", "\x06"),
        ("ctrl+b", "\x02"),
        ("ctrl+e", "\x05"),
        ("ctrl+j", "\n"),
        ("up", "\x1b[A"),
        ("ctrl+left", "\x1b[1;5D"),
        ("alt+left", "\x1bb"),
        ("escape", "\x1b"),
        ("enter", "\r"),
    ] {
        app.press_key(keys).unwrap();
        assert_eq!(shell.typed(), sends, "{keys}");
    }
    // It sends nothing for these, and they do nothing behind it.
    for keys in ["ctrl+.", "ctrl+,", "ctrl+shift+a", "ctrl+shift+left"] {
        app.press_key(keys).unwrap();
    }
    seconds(&mut app, 1);
    assert_eq!(count(&app, "role:tab"), tabs);
    assert_eq!(count(&app, HIDES), 1);

    // Those of the tabs work the terminals.
    app.press_key("ctrl+shift+t").unwrap();
    seconds(&mut app, 1);
    fake.shell(1).typed();
    app.press_key("ctrl+l").unwrap();
    assert_eq!(fake.shell(1).typed(), "\x0c");
    app.press_key("ctrl+tab").unwrap();
    seconds(&mut app, 1);
    app.press_key("ctrl+l").unwrap();
    assert_eq!(
        fake.shell(0).typed().trim_start_matches(|c| c != '\x0c'),
        "\x0c"
    );
    app.press_key("ctrl+`").unwrap();
    gone(&mut app, HIDES);
    app.press_key("ctrl+n").unwrap();
    app.wait_for("role:tab >> text:New thread").unwrap();
}

#[test]
fn a_terminal_is_as_large_as_the_window_lets_it() {
    let (mut app, fake) = shown();
    let before = *fake.shell(0).size.lock().unwrap();
    app.set_viewport(size(px(560.0), px(360.0))).unwrap();
    app.run_for(Duration::from_millis(500)).unwrap();
    let after = *fake.shell(0).size.lock().unwrap();
    assert!(after.cols < before.cols && after.rows < before.rows);
    assert!(after.cols > 40 && after.rows > 10);
    let panel = bounds(&app, "label:Terminal >> nth=0");
    assert!(panel.size.width.0 > 0.0);
}
