//! The sidebar on the right and the tabs it opens, on a folder that is
//! really there.

use std::fs;
use std::sync::Arc;

use nsh_testing::{DragOptions, Headless, MemoryStorage};
use serde_json::json;

use super::*;
use crate::storage::WORK_KEY;
use crate::testing::Folder;

const MAIN_RS: &str = "fn main() {\n    println!(\"one\");\n}\n";

/// An app with one thread, which works in the folder.
pub(super) fn app_in(folder: &Folder) -> (Headless, Arc<MemoryStorage>) {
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
    let storage = MemoryStorage::new(kept);
    (start_on(storage.clone(), Arc::default(), true), storage)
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
