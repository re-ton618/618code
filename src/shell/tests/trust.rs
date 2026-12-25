//! What is asked of a folder that brings code, on screen.

use std::sync::atomic::Ordering;

use super::folder::{app_on, wait_for_git as wait_for};
use super::*;
use crate::storage::WORK_KEY;
use crate::testing::Folder;

const FIELD: &str = "label:Message";
const ASKS: &str = "This folder brings code of its own";
const EXTENSION: &str = ".omp/extensions/guard.ts";

fn app(name: &str) -> (Headless, Arc<Fake>, Arc<MemoryStorage>, Folder) {
    let folder = Folder::new(name, &[(EXTENSION, "")]);
    let fake = Arc::new(Fake::default());
    fake.loads_code.store(true, Ordering::Relaxed);
    let (app, storage) = app_on(&folder, fake.clone());
    (app, fake, storage, folder)
}

fn shows(what: &'static str) -> impl Fn(&Headless) -> bool {
    move |app| app.shows(what)
}

#[test]
fn a_first_message_waits_for_the_answer_in_the_thread() {
    let (mut app, fake, storage, _folder) = app("trust-first");
    app.type_text(FIELD, "Go").unwrap();
    app.press_key("enter").unwrap();
    wait_for(&mut app, "the question", shows(ASKS));
    assert!(app.shows(".omp/extensions/guard.ts (extension)"));
    assert_eq!(fake.started(), 0);
    app.press("label:Go on without it").unwrap();
    wait_for(&mut app, "the process", |_| fake.started() == 1);
    assert!(fake.args().contains("--no-extensions"));
    assert!(!app.shows(ASKS) && app.shows("Left out"));
    seconds(&mut app, 3);
    assert!(storage.entries()[WORK_KEY].contains(r#""runs":false"#));
}

#[test]
fn the_menu_of_commands_leads_to_it() {
    let (mut app, fake, _storage, _folder) = app("trust-menu");
    app.type_text(FIELD, "/co").unwrap();
    wait_for(&mut app, "the row", shows("code"));
    assert!(!app.shows(ASKS));
    app.press_key("escape").unwrap();
    app.type_text(FIELD, "de").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for(&format!("text:{ASKS}")).unwrap();
    app.press("label:Let it run").unwrap();
    app.wait_for_gone(&format!("text:{ASKS}"), SOON).unwrap();
    // Nothing else waits for a process.
    assert_eq!(fake.started(), 0);
}
