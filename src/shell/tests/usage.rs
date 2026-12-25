//! The Usage tab, on files that the agents wrote.

use std::fs;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

use super::*;
use crate::ledger::Places;
use crate::storage::WORK_KEY;
use crate::testing::Folder;

const OMP: &str = include_str!("../../ledger/tests/omp.jsonl");
const CLAUDE: &str = include_str!("../../ledger/tests/claude.jsonl");
const PI: &str = include_str!("../../ledger/tests/pi.jsonl");
const IN_OMP: &str = ".omp/agent/sessions/-tmp-harbor/a.jsonl";
const IN_CLAUDE: &str = ".claude/projects/-tmp-harbor/a.jsonl";
/// What OMP knows the conversation in its file by.
const SESSION: &str = "01a2aa6e-fc11-712c-b04f-d94212de344c";

/// The tab, opened from the menu, of an app with one thread: the one in
/// OMP's file.
fn opened(home: &Folder) -> Headless {
    let work = json!({
        "projects": [{ "id": 0, "folder": "/tmp/618-usage/harbor" }],
        "threads": [{
            "id": 1, "title": "Append a line", "project": 0, "profile": 0, "model": "",
            "effort": "low", "permission": "full", "session": SESSION, "changed_at": 0,
        }],
        "next_thread": 2,
    });
    let storage = MemoryStorage::new([(WORK_KEY.to_owned(), work.to_string())]);
    let fake = Arc::new(Fake::default());
    *fake.places.lock().unwrap() = Places {
        home: Some(home.to_path_buf()),
        data: None,
    };
    let mut app = start_on(storage, fake, true);
    app.press("label:File").unwrap();
    app.press("text:Usage").unwrap();
    app.wait_for("role:tab >> text:Usage").unwrap();
    app
}

#[test]
fn it_tells_what_was_used_and_goes_on_while_it_shows() {
    let home = Folder::new("usage-tab", &[(IN_OMP, OMP)]);
    let mut app = opened(&home);
    // The files are of three weeks ago.
    app.wait_for("text:No agent was used in the last 7 days.")
        .unwrap();
    app.press("label:30 days").unwrap();
    app.wait_for("label:Model calls: 4, ").unwrap();
    // No list has the model, so nobody knows what the cache saved.
    app.wait_for("label:Saved by the cache: Unknown, 49% read from it")
        .unwrap();

    // An agent is used somewhere, and the tab does not have to be asked.
    let pi = home.join(".pi/agent/sessions/harbor/a.jsonl");
    fs::create_dir_all(pi.parent().unwrap()).unwrap();
    fs::write(&pi, PI).unwrap();
    seconds(&mut app, 12);
    app.wait_for("label:Model calls: 6, ").unwrap();
}

#[test]
fn a_thread_of_the_app_opens_from_its_list() {
    let home = Folder::new("usage-thread", &[(IN_OMP, OMP), (IN_CLAUDE, CLAUDE)]);
    let mut app = opened(&home);
    app.press("label:All time").unwrap();
    app.wait_for("text:Look at the notes").unwrap();
    app.press("label:Open 1. Append a line: <$0.01, 45k tokens")
        .unwrap();
    app.wait_for("role:tab >> text:Append a line").unwrap();
}

#[test]
fn an_archived_thread_is_only_a_line_of_the_list() {
    let home = Folder::new("usage-archived", &[(IN_OMP, OMP)]);
    let mut app = opened(&home);
    app.press("label:All time").unwrap();
    app.wait_for("label:Open 1. Append a line: <$0.01, 45k tokens")
        .unwrap();
    app.right_click("label:Append a line").unwrap();
    app.press("text:Archive").unwrap();
    gone(&mut app, "label:Open 1. Append a line: <$0.01, 45k tokens");
    // It is called what OMP has it as.
    let asked = "Read notes.txt with the read tool, then tell me its content in one word.";
    app.wait_for(&format!("label:1. {asked}: <$0.01, 45k tokens"))
        .unwrap();
}
