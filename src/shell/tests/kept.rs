//! What is kept for the next run, and what the user is told where something
//! cannot be.

use std::sync::Arc;

use nsh_core::PasteEvent;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::{seconds, start, start_on, start_with};
use crate::storage::{LAYOUT_KEY, SETTINGS_KEY, WORK_KEY};
use crate::testing::Folder;

const FIELD: &str = "label:Message";
const UNKEPT: &str = "will not be there after a restart";

fn unread(key: &str) -> String {
    format!("{key}.unread")
}

fn value(storage: &MemoryStorage, key: &str) -> Value {
    serde_json::from_str(&storage.entries()[key]).unwrap()
}

fn holding(entries: &[(&str, &Value)]) -> Arc<MemoryStorage> {
    let entries = entries
        .iter()
        .map(|(key, of)| ((*key).to_owned(), of.to_string()));
    MemoryStorage::new(entries)
}

/// Two threads, one of an agent that is not known yet.
fn work() -> Value {
    let thread = |id: u32, title: &str, agent: &str| {
        json!({"id": id, "title": title, "project": 0, "profile": 0, "model": "a/b",
            "effort": "low", "permission": "ask", "session": format!("s-{id}"),
            "changed_at": 5, "agent": agent, "draft": format!("Draft {id}")})
    };
    json!({"projects": [{"id": 0, "folder": "/nowhere/harbor"}], "next_thread": 3,
        "threads": [thread(1, "Known", "omp"), thread(2, "Later", "claude")]})
}

fn settings() -> Value {
    let profile = |id: u32, name: &str, agent: &str| {
        json!({"id": id, "name": name, "model": "a/b", "effort": "low",
            "permission": "ask", "agent": agent})
    };
    json!({"theme": "light-modern", "volume": 55, "when_closed": "hide",
        "alerts": {"finished_sound": false, "failed": "loud"},
        "profiles": [profile(0, "Mine", "omp"), profile(1, "Later", "claude")]})
}

/// Something is typed, and kept.
fn types(app: &mut Headless, text: &str) {
    app.type_text(FIELD, text).unwrap();
    seconds(app, 3);
}

#[test]
fn a_save_that_is_not_read_whole_is_copied_before_it_is_written_over() {
    let (work, settings) = (work(), settings());
    let storage = holding(&[(WORK_KEY, &work), (SETTINGS_KEY, &settings)]);
    let run = |text: &str| {
        let mut app = start_on(storage.clone(), Arc::default(), true);
        app.wait_for("text:Known").unwrap();
        assert!(!app.shows("Later"));
        app.press("text:Known >> nth=0").unwrap();
        types(&mut app, text);
        app.press("label:File").unwrap();
        app.press("text:Always full size").unwrap();
        seconds(&mut app, 1);
    };
    run("One");
    assert_eq!(value(&storage, &unread(WORK_KEY)), work);
    assert_eq!(value(&storage, &unread(SETTINGS_KEY)), settings);
    let now = value(&storage, SETTINGS_KEY);
    assert_eq!(now["theme"], "light-modern");
    assert_eq!(
        (&now["volume"], &now["when_closed"]),
        (&json!(55), &json!("go-on"))
    );
    assert_eq!(now["working_composer"], "full");
    assert_eq!(now["alerts"]["finished_sound"], false);
    assert_eq!(now["alerts"]["failed"], true);
    // What was passed over goes on as it was.
    assert_eq!(now["profiles"][1], settings["profiles"][1]);
    assert_eq!(value(&storage, WORK_KEY)["threads"][1], work["threads"][1]);

    // The next run passes over the same, and has nothing older to copy.
    run("Two");
    assert_eq!(value(&storage, &unread(WORK_KEY)), work);
    assert_eq!(value(&storage, &unread(SETTINGS_KEY)), settings);
}

#[test]
fn a_later_save_that_would_lose_something_takes_the_place_of_the_copy() {
    let mut later = work();
    later["threads"][0]["effort"] = json!("ultra");
    let earlier = work().to_string();
    let entries = [
        (WORK_KEY.to_owned(), later.to_string()),
        (unread(WORK_KEY), earlier),
    ];
    let storage = MemoryStorage::new(entries);
    let mut app = start_on(storage.clone(), Arc::default(), true);
    app.press("text:Known >> nth=0").unwrap();
    types(&mut app, "One");
    assert_eq!(value(&storage, &unread(WORK_KEY)), later);
}

#[test]
fn a_save_that_is_no_save_is_copied_too() {
    let entries = [
        (WORK_KEY.to_owned(), "{\"threads\":[".to_owned()),
        (LAYOUT_KEY.to_owned(), "{\"windows\":3}".to_owned()),
    ];
    let storage = MemoryStorage::new(entries);
    drop(start_on(storage.clone(), Arc::default(), true));
    assert_eq!(storage.entries()[&unread(WORK_KEY)], "{\"threads\":[");
    assert_eq!(storage.entries()[&unread(LAYOUT_KEY)], "{\"windows\":3}");
}

#[test]
fn a_copy_that_has_no_room_beside_the_save_is_a_file() {
    let folder = Folder::new("kept-copy", &[("a", "")]);
    let work = work().to_string();
    let room = 5 * 1024 * 1024 - 100;
    let entries = [
        (WORK_KEY.to_owned(), work.clone()),
        filler(room - work.len()),
    ];
    let storage = MemoryStorage::new(entries);
    let files = Some(folder.to_path_buf());
    drop(start_with(storage.clone(), Arc::default(), true, files));
    let copy = std::fs::read_to_string(folder.join(unread(WORK_KEY))).unwrap();
    assert_eq!(copy, work);
}

/// Something else that takes this much room.
fn filler(size: usize) -> (String, String) {
    ("filler".to_owned(), "x".repeat(size))
}

fn log() -> String {
    "2026-12-24 12:00:00 INFO harbor: request took 12ms\n".repeat(110_000)
}

/// What is in the files beside the save.
fn files(folder: &Folder) -> Vec<String> {
    let files = std::fs::read_dir(folder.join("texts")).unwrap();
    let read = files.map(|file| std::fs::read_to_string(file.unwrap().path()));
    read.collect::<Result<_, _>>().unwrap()
}

#[test]
fn a_huge_paste_is_kept_beside_the_save_for_as_long_as_it_waits() {
    let folder = Folder::new("kept-texts", &[("a", "")]);
    let storage = holding(&[(WORK_KEY, &work())]);
    let run = || {
        let files = Some(folder.to_path_buf());
        let mut app = start_with(storage.clone(), Arc::default(), true, files);
        app.press("text:Known >> nth=0").unwrap();
        app
    };
    let mut app = run();
    app.paste(FIELD, &PasteEvent::new(log())).unwrap();
    seconds(&mut app, 3);
    assert!(!app.shows(UNKEPT));
    assert!(files(&folder) == [log()]);
    assert!(storage.entries()[WORK_KEY].len() < 10_000);
    drop(app);

    let mut app = run();
    app.wait_for("text:Pasted, 110k lines").unwrap();
    app.press("label:Remove pasted text").unwrap();
    types(&mut app, "a");
    types(&mut app, "b");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_text_that_cannot_be_kept_is_told_of_and_keeps_nothing_else_from_it() {
    let storage = MemoryStorage::new(None);
    // The app has no folder here.
    let mut app = start(storage.clone());
    app.paste(FIELD, &PasteEvent::new(log())).unwrap();
    seconds(&mut app, 3);
    app.wait_for(&format!("text:/{UNKEPT}/")).unwrap();
    app.press("label:New thread").unwrap();
    types(&mut app, "Another one entirely");
    assert!(storage.entries()[WORK_KEY].contains("Another one entirely"));

    // Put away, it is told no more, until there is another reason.
    app.press("label:Dismiss").unwrap();
    types(&mut app, " and more");
    assert!(!app.shows(UNKEPT));

    // The mark of what is gone is not left in the message.
    let mut app = start_on(storage, Arc::default(), true);
    seconds(&mut app, 1);
    assert!(!app.shows("\u{24f5}"));
}

#[test]
fn a_save_that_is_refused_is_told_of() {
    let storage = MemoryStorage::new([filler(5 * 1024 * 1024 - 200)]);
    let mut app = start(storage.clone());
    types(&mut app, "One");
    app.wait_for(&format!("text:/{UNKEPT}/")).unwrap();
    assert!(!storage.entries().contains_key(WORK_KEY));
}

#[test]
fn the_threads_are_kept_as_the_app_ends_whatever_told_of_a_change() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    seconds(&mut app, 3);
    assert!(!storage.entries().contains_key(WORK_KEY));
    drop(app);
    assert!(storage.entries()[WORK_KEY].contains("Fix login"));
}
