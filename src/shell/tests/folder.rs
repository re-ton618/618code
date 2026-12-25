//! The sidebar on the right and the tabs it opens, on a folder that is
//! really there.

use std::fs;
use std::sync::Arc;

use nsh_testing::{DragOptions, Headless, MemoryStorage};
use serde_json::json;

use super::agents::{result, send};
use super::*;
use crate::storage::WORK_KEY;
use crate::testing::Folder;

const MAIN_RS: &str = "fn main() {\n    println!(\"one\");\n}\n";

/// An app with one thread, which works in the folder.
pub(super) fn app_in(folder: &Folder) -> (Headless, Arc<MemoryStorage>) {
    let storage = one_thread_in(folder);
    (start_on(storage.clone(), Arc::default(), true), storage)
}

/// What such an app was left with.
fn one_thread_in(folder: &Folder) -> Arc<MemoryStorage> {
    let thread = json!({
        "id": 1, "title": "Tidy up", "project": 0, "profile": 0, "model": "",
        "effort": "low", "permission": "full", "session": null, "changed_at": 0,
    });
    let work = json!({
        "projects": [{ "id": 0, "folder": folder.to_str().unwrap() }],
        "threads": [thread], "next_thread": 2,
    });
    let layout = json!({ "windows": [{
        "id": 0, "layout": "h(t(thread-1*))", "focus": "thread-1",
        "sidebar": { "shown": true, "share": 0.18 },
    }] });
    let kept = [(WORK_KEY, work), (LAYOUT_KEY, layout)];
    let kept = kept.map(|(key, value)| (key.to_owned(), value.to_string()));
    MemoryStorage::new(kept)
}

/// Presses what is there once the folder was read.
fn press(app: &mut Headless, selector: &str) {
    app.wait_for(selector).unwrap();
    app.press(selector).unwrap();
}

#[test]
fn a_file_and_its_changes_open_and_follow_it() {
    let files = [("src/main.rs", MAIN_RS), ("notes.txt", "a\n")];
    let folder = Folder::repository("follow", &files);
    let (mut app, _) = app_in(&folder);
    assert_eq!(count(&app, "label:Expand src"), 0);
    app.press("label:Show files and changes").unwrap();
    press(&mut app, "label:Expand src");
    press(&mut app, "label:src/main.rs");
    app.wait_for("role:tab >> text:main.rs").unwrap();
    app.wait_for("text:3 lines").unwrap();

    // It is looked at again as the sidebar comes back.
    fs::write(folder.join("src/main.rs"), MAIN_RS.replace("one", "two")).unwrap();
    fs::remove_file(folder.join("notes.txt")).unwrap();
    app.press("label:Hide files and changes").unwrap();
    app.press("label:Show files and changes").unwrap();
    app.wait_for("label:notes.txt, deleted").unwrap();
    app.press("label:Git").unwrap();
    app.wait_for("text:main").unwrap();
    press(&mut app, "label:src/main.rs, modified");
    app.wait_for("text:main.rs \u{b7} changes").unwrap();
    app.wait_for("text:/println!..two/").unwrap();
    app.wait_for("text:/println!..one/").unwrap();
    app.wait_for("text:Lines 1\u{2013}3").unwrap();
}

#[cfg(unix)]
#[test]
fn the_files_are_there_while_git_does_not_answer() {
    let files = [("a.txt", "one\n"), ("b.txt", "one\n")];
    let folder = Folder::repository("waits", &files);
    // A filter of the user's, which `git` waits for.
    let waits = "until [ -e go ]; do sleep 0.02; done; cat";
    folder.git(&["config", "filter.waits.clean", waits]);
    fs::write(folder.join(".git/info/attributes"), "a.txt filter=waits\n").unwrap();
    fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
    let (mut app, _) = app_in(&folder);
    app.press("label:Show files and changes").unwrap();
    press(&mut app, "label:a.txt");
    app.wait_for("text:2 lines").unwrap();
    press(&mut app, "label:b.txt");
    app.wait_for("text:1 line").unwrap();
    assert_eq!(count(&app, "label:a.txt, modified"), 0);
    fs::write(folder.join("go"), "").unwrap();
    app.wait_for("label:a.txt, modified").unwrap();
}

#[test]
fn the_sidebar_is_there_again_and_the_files_are_not() {
    let folder = Folder::new("again", &[("a.txt", "a\n")]);
    let (mut app, storage) = app_in(&folder);
    app.press_key("ctrl+e").unwrap();
    press(&mut app, "label:a.txt");
    app.wait_for("role:tab >> text:a.txt").unwrap();
    app.press("label:Git").unwrap();
    app.wait_for("text:This folder is in no git repository.")
        .unwrap();
    let width = |app: &Headless| {
        bounds(app, "text:This folder is in no git repository.")
            .size
            .width
    };
    let was = width(&app);
    let by = point(px(-60.0), px(0.0));
    app.drag(
        "label:Resize the sidebar >> nth=1",
        by,
        DragOptions::default(),
    )
    .unwrap();
    assert!((width(&app) - was - px(60.0)).0.abs() < 2.0);
    let dragged = width(&app);
    seconds(&mut app, 1);

    let mut app = start_on(storage, Arc::default(), true);
    app.wait_for("text:This folder is in no git repository.")
        .unwrap();
    assert!((width(&app) - dragged).0.abs() < 2.0);
    assert_eq!(count(&app, "role:tab"), 1);
}

#[test]
fn the_last_turn_has_what_changed_in_it_and_stays_so() {
    let files = [("a.txt", "one\n"), ("b.txt", "one\n"), ("c.txt", "one\n")];
    let folder = Folder::repository("last-turn", &files);
    let kept = Folder::new("last-turn-kept", &[]);
    let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
    write("a.txt", "one\ntwo\n");
    write("b.txt", "one\ntwo\n");
    let storage = one_thread_in(&folder);
    let fake = Arc::new(Fake::default());
    let start = |fake| start_with(storage.clone(), fake, true, Some(kept.to_path_buf()));
    let mut app = start(fake.clone());
    app.press("label:Show files and changes").unwrap();
    app.press("label:Git").unwrap();
    press(&mut app, "label:Last turn");
    app.wait_for("text:/^No turn to show yet/").unwrap();

    let prompt = send(&mut app, &fake, "Tidy up", "Go on");
    app.wait_for("label:This turn").unwrap();
    app.wait_for("text:No changes seen so far.").unwrap();
    app.wait_until("its beginning is noted", SOON * 5, |_| {
        storage.entries()[WORK_KEY].contains("\"began\"")
    })
    .unwrap();
    write("b.txt", "one\ntwo\nthree\nfour\n");
    let call = |kind: &str, more: serde_json::Value| {
        let mut said = json!({ "type": kind, "toolCallId": "c1", "toolName": "bash" });
        let said_more = more.as_object().unwrap().clone();
        said.as_object_mut().unwrap().extend(said_more);
        fake.says(said);
    };
    call(
        "tool_execution_start",
        json!({ "args": { "command": "make" } }),
    );
    let ended = json!({ "isError": false, "result": { "content": [] } });
    call("tool_execution_end", ended);
    app.wait_for("label:b.txt, modified").unwrap();
    assert_eq!(count(&app, "label:a.txt, modified"), 0);
    app.press("label:b.txt, modified").unwrap();
    app.wait_for("text:b.txt \u{b7} last turn").unwrap();
    app.wait_for("text:/last turn of .Tidy up/").unwrap();
    app.wait_for("text:three").unwrap();

    fake.says(result(&prompt));
    app.wait_for("label:Last turn").unwrap();
    app.wait_until("its end is noted", SOON * 5, |_| {
        storage.entries()[WORK_KEY].contains("\"ended\":\"")
    })
    .unwrap();
    // What comes after is not of it.
    write("c.txt", "two\n");
    write("b.txt", "one\n");
    app.press("label:Hide files and changes").unwrap();
    app.press("label:Show files and changes").unwrap();
    app.press("label:All changes").unwrap();
    app.wait_for("label:c.txt, modified").unwrap();
    app.wait_for("label:a.txt, modified").unwrap();
    app.press("label:Last turn").unwrap();
    app.wait_for("label:b.txt, modified").unwrap();
    assert_eq!(count(&app, "label:/, modified$/"), 1);
    seconds(&mut app, 1);
    drop(app);

    let mut app = start(Arc::default());
    app.wait_for("label:b.txt, modified").unwrap();
    assert_eq!(count(&app, "label:/, modified$/"), 1);
    assert!(app.shows("+2"));
}

#[cfg(unix)]
#[test]
fn all_changes_are_there_while_the_last_turn_is_looked_up() {
    let folder = Folder::repository("both-looks", &[("a.txt", "one\n")]);
    let kept = Folder::new("both-looks-kept", &[]);
    let storage = one_thread_in(&folder);
    let fake = Arc::new(Fake::default());
    let mut app = start_with(
        storage.clone(),
        fake.clone(),
        true,
        Some(kept.to_path_buf()),
    );
    app.press("label:Show files and changes").unwrap();
    app.press("label:Git").unwrap();
    press(&mut app, "label:Last turn");
    send(&mut app, &fake, "Tidy up", "Go on");
    app.wait_until("its beginning is noted", SOON * 5, |_| {
        storage.entries()[WORK_KEY].contains("\"began\"")
    })
    .unwrap();
    // A repository within, with a filter of its own that git waits for.
    let within = folder.join("within");
    fs::create_dir(&within).unwrap();
    folder.git(&["-C", "within", "init", "-q"]);
    fs::write(within.join("b.txt"), "one\n").unwrap();
    folder.git(&["-C", "within", "add", "-A"]);
    folder.git(&["-C", "within", "commit", "-qm", "First"]);
    let waits = "touch ../waits; until [ -e ../go ]; do sleep 0.02; done; cat";
    folder.git(&["-C", "within", "config", "filter.waits.clean", waits]);
    fs::write(within.join(".git/info/attributes"), "b.txt filter=waits\n").unwrap();
    fs::write(within.join("b.txt"), "two\n").unwrap();
    fs::write(folder.join("a.txt"), "two\n").unwrap();
    app.press("label:Hide files and changes").unwrap();
    app.press("label:Show files and changes").unwrap();
    app.wait_until("the turn is looked up", SOON * 5, |_| {
        folder.join("waits").exists()
    })
    .unwrap();
    app.press("label:All changes").unwrap();
    app.wait_for("label:a.txt, modified").unwrap();
    app.press("label:This turn").unwrap();
    assert_eq!(count(&app, "label:a.txt, modified"), 0);
    fs::write(folder.join("go"), "").unwrap();
    app.wait_for("label:a.txt, modified").unwrap();
    app.wait_for("label:within, added").unwrap();
}
