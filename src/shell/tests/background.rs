//! The app as its window closes: it goes on, is there again as it was left,
//! or ends, and asks before it cuts an agent short.

use std::sync::Arc;
use std::time::Duration;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

#[cfg(target_os = "linux")]
use super::SOON;
use super::agents::{AUDIO, app, chunk, result, send};
use super::{count, gone, seconds, start_on};
use crate::storage::{SETTINGS_KEY, WORK_KEY};
use crate::testing::Fake;

const KEEP: &str = "label:Keep running";
const QUIT: &str = "label:Quit";
const CANCEL: &str = "label:Cancel";

/// The app of the test world or, `empty`, with nothing in it, as this
/// setting has it.
fn set(when_closed: &str, empty: bool) -> Headless {
    let kept = json!({ "when_closed": when_closed }).to_string();
    let storage = MemoryStorage::new([(SETTINGS_KEY.to_owned(), kept)]);
    start_on(storage, Arc::<Fake>::default(), empty)
}

fn close(app: &mut Headless) {
    app.press_window_close("main").unwrap();
}

#[test]
fn a_turn_goes_on_without_a_window_and_is_there_as_one_opens_again() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    fake.says(chunk("One"));
    app.wait_for("text:One").unwrap();
    app.type_text("label:Message", "And then").unwrap();
    close(&mut app);
    assert!(app.window_ids().unwrap().is_empty());
    assert!(!app.quit());

    fake.says(chunk(" and two"));
    fake.says(result(&prompt));
    seconds(&mut app, 3);
    assert!(!fake.ended(0));
    app.reopen().unwrap();
    assert_eq!(app.window_ids().unwrap(), ["main"]);
    app.wait_for("text:One and two").unwrap();
    app.wait_for("text:And then").unwrap();
}

#[test]
fn it_asks_where_it_is_to_and_does_as_it_is_told() {
    let mut app = set("ask", false);
    close(&mut app);
    app.wait_for("text:/^5 agents are not done yet.*quitting stops it/")
        .unwrap();
    app.press(CANCEL).unwrap();
    gone(&mut app, KEEP);
    assert_eq!(app.window_ids().unwrap(), ["main"]);

    // The keyboard is on what does no harm.
    close(&mut app);
    app.wait_for(KEEP).unwrap();
    seconds(&mut app, 1);
    app.press_key("enter").unwrap();
    assert!(app.window_ids().unwrap().is_empty());
    app.reopen().unwrap();
    app.wait_for("label:File").unwrap();
    assert_eq!(count(&app, KEEP), 0);

    // What it does to the agents was told.
    close(&mut app);
    app.press(QUIT).unwrap();
    assert!(app.quit());
}

#[test]
fn it_ends_with_its_window_where_it_is_to_and_warns_of_agents_at_work() {
    let mut app = set("quit", true);
    close(&mut app);
    assert!(app.quit());

    let mut app = set("quit", false);
    close(&mut app);
    app.wait_for("text:/^5 agents are not done yet/").unwrap();
    assert!(!app.quit());
    app.press_key("escape").unwrap();
    gone(&mut app, QUIT);
    assert!(!app.quit());
}

#[test]
fn quit_in_the_menu_ends_it_whatever_is_set_and_warns_of_agents_at_work() {
    let mut idle = set("go-on", true);
    idle.press("label:File").unwrap();
    idle.press("text:Quit").unwrap();
    assert!(idle.quit());

    let mut app = set("go-on", false);
    app.press("label:File").unwrap();
    app.press("text:Quit").unwrap();
    app.wait_for("text:Quit and stop the agents?").unwrap();
    app.press(CANCEL).unwrap();
    gone(&mut app, CANCEL);
    assert!(!app.quit());

    // Asked for while no window is there, it is asked in one.
    close(&mut app);
    assert!(app.window_ids().unwrap().is_empty());
    app.quit_request().unwrap();
    app.wait_for("text:Quit and stop the agents?").unwrap();
    app.press(QUIT).unwrap();
    assert!(app.quit());
}

#[test]
fn enter_answers_the_question_and_sends_nothing_that_is_typed_behind_it() {
    let mut app = set("go-on", false);
    app.type_text("label:Message", "Not yet").unwrap();
    app.quit_request().unwrap();
    app.wait_for(CANCEL).unwrap();
    seconds(&mut app, 1);
    app.press_key("enter").unwrap();
    gone(&mut app, CANCEL);
    app.wait_for("text:Not yet").unwrap();
    assert!(!app.quit());
}

/// Elsewhere the app does not see to that, and has no setting for it.
#[cfg(target_os = "linux")]
#[test]
fn the_computer_stays_awake_while_an_agent_works_and_not_longer() {
    let fake = Arc::<Fake>::default();
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    app.wait_until("it is held", SOON, |_| fake.keeps_awake())
        .unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Background").unwrap();
    app.press("label:May sleep").unwrap();
    seconds(&mut app, 1);
    assert!(!fake.keeps_awake());
    app.press("label:Stays awake").unwrap();
    app.wait_until("it is held", SOON, |_| fake.keeps_awake())
        .unwrap();
}

#[test]
fn a_pane_that_filled_the_window_fills_it_again() {
    const FILLS: &str = "label:Show all panes";
    let (mut app, _) = app(false);
    app.press_key("ctrl+shift+f").unwrap();
    app.wait_for(FILLS).unwrap();
    close(&mut app);
    app.reopen().unwrap();
    app.wait_for(FILLS).unwrap();
}

#[test]
fn what_is_typed_is_kept_while_it_goes_on_and_as_the_system_ends_the_app() {
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), Arc::<Fake>::default(), false);
    let kept = |text: &str| {
        let entries = storage.entries();
        entries
            .get(WORK_KEY)
            .is_some_and(|work| work.contains(text))
    };
    let type_on = |app: &mut Headless, words: std::ops::Range<u32>| {
        for word in words {
            app.type_text("label:Message", &format!("w{word} "))
                .unwrap();
            app.run_for(Duration::from_millis(200)).unwrap();
        }
    };
    // Never at rest for long enough.
    type_on(&mut app, 0..5);
    assert!(!kept("w0"));
    type_on(&mut app, 5..15);
    assert!(kept("w0 "));
    app.type_text("label:Message", "the end").unwrap();
    assert!(!kept("the end"));
    drop(app);
    assert!(kept("the end"));
}
