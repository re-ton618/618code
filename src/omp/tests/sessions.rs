//! What is read of the files OMP keeps its conversations in. The one here is
//! of a real session, without what nobody looks at and with less in the lists.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use crate::agent::{Millis, ThreadId};
use crate::omp::sessions;
use crate::search::{Hit, Keeper, Library, Place, Request};
use crate::testing::Folder;
use crate::words::Words;

const KEPT: &str = include_str!("session.jsonl");
const ID: &str = "01a2aa6e-c444-7712-84f7-2cd6231657d8";
/// The last entry of it, and when the app started.
const LAST: &str = "90943ee2";
const EPOCH: Millis = 1_798_155_700_000;

struct Bench {
    folder: Folder,
    library: Library,
}

impl Bench {
    fn new(name: &str) -> Self {
        let file = format!("-app/2026-12-24T23-41-55-652Z_{ID}.jsonl");
        let folder = Folder::new(name, &[(&file, KEPT)]);
        let sessions = sessions::within(folder.to_path_buf());
        Self {
            library: Library::new(vec![Box::new(sessions)]),
            folder,
        }
    }

    fn file(&self) -> PathBuf {
        sessions::within(self.folder.to_path_buf()).files()[ID].clone()
    }

    fn add(&self, entry: Value) {
        let mut file = OpenOptions::new().append(true).open(self.file()).unwrap();
        writeln!(file, "{entry}").unwrap();
    }

    fn look(&self, words: &str) -> Vec<Hit> {
        self.look_as(words, place(1))
    }

    fn look_as(&self, words: &str, place: Place) -> Vec<Hit> {
        let request = Request {
            words: Words::of(words).unwrap(),
            places: vec![place],
        };
        let mut found = Vec::new();
        let given_up = AtomicBool::new(false);
        self.library
            .look(&request, EPOCH, &given_up, |hits| found.extend(hits));
        found
    }
}

fn place(thread: u32) -> Place {
    Place {
        thread: ThreadId(thread),
        session: ID.into(),
        typed: [].into(),
    }
}

/// The lines, with what was found in brackets.
fn lines(hits: &[Hit]) -> Vec<String> {
    let line = |hit: &Hit| {
        let whose = if hit.users { "> " } else { "" };
        let (line, mark) = (&hit.line, hit.mark.clone());
        format!(
            "{whose}{}[{}]{}",
            &line[..mark.start],
            &line[mark.clone()],
            &line[mark.end..]
        )
    };
    hits.iter().map(line).collect()
}

fn says(id: &str, parent: &str, role: &str, text: &str) -> Value {
    json!({
        "type": "message", "id": id, "parentId": parent,
        "message": {
            "role": role, "attribution": "user", "timestamp": EPOCH + 200_000,
            "content": [{ "type": "text", "text": text }],
        },
    })
}

#[test]
fn what_was_said_is_found_and_nothing_else_that_is_kept() {
    let bench = Bench::new("sessions-said");
    // Bold and code in one, in other capitals, and in what was asked.
    assert_eq!(
        lines(&bench.look("USE copper  lantern roofs")),
        ["\u{2026}lantern rooms [use copper lantern roofs] for durability."]
    );
    let lantern = bench.look("the lantern");
    assert_eq!(
        lines(&lantern),
        [
            "> \u{2026}color does [the lantern] have?",
            "> \u{2026}me which color [the lantern] has, with the choices copper and brass.",
            "[The lantern] room houses the lens and lamp.",
        ],
        "the last one first"
    );
    assert_eq!(lantern[0].at, 125_797, "in the time of the app");
    assert_eq!(
        &*lantern[0].text,
        "Copper\u{1e}Which color does the lantern have?"
    );
    // The system prompt, a thought, a call of a tool and what it printed.
    for hidden in ["trusted coding", "radio options", "ls -la\"", "drwxr"] {
        assert!(bench.look(hidden).is_empty(), "{hidden}");
    }
    assert!(bench.look("no such words").is_empty());
}

#[test]
fn a_file_is_read_once_and_again_after_more_was_said() {
    let bench = Bench::new("sessions-again");
    assert!(bench.look("a new word").is_empty());
    let known = fs::metadata(bench.file()).unwrap().modified().unwrap();
    // As large and as old as it was, it is not looked at.
    let other = KEPT.replace("Copper it is.", "A new word...");
    assert_eq!(other.len(), KEPT.len());
    fs::write(bench.file(), other).unwrap();
    let file = OpenOptions::new().write(true).open(bench.file()).unwrap();
    file.set_modified(known).unwrap();
    assert!(bench.look("a new word").is_empty());

    bench.add(says("e1", LAST, "assistant", "Here is a **new** word."));
    assert_eq!(bench.look("a new word").len(), 2);
    // A line that is only half written is not one yet.
    let mut file = OpenOptions::new().append(true).open(bench.file()).unwrap();
    write!(file, r#"{{"type":"message","id":"e2","parentId":"e1","mes"#).unwrap();
    assert_eq!(bench.look("a new word").len(), 2);
}

#[test]
fn a_way_that_was_left_and_what_agents_tell_one_another_are_not_found() {
    let bench = Bench::new("sessions-ways");
    bench.add(says("e1", LAST, "user", "Try the windmill"));
    bench.add(says("e2", LAST, "user", "Try the lighthouse again"));
    bench.add(json!({
        "type": "custom_message", "customType": "async-result", "attribution": "agent",
        "id": "e3", "parentId": "e2", "content": "The windmill has completed.",
    }));
    assert!(bench.look("windmill").is_empty());
    let found = bench.look("try the lighthouse");
    assert_eq!(lines(&found), ["> [Try the lighthouse] again"]);

    // What went to the model in other words is found as it was typed.
    let typed = Place {
        typed: [(200_000, SharedString::from("/review the pier"))].into(),
        ..place(1)
    };
    assert!(
        bench
            .look_as("try the lighthouse", typed.clone())
            .is_empty()
    );
    let found = bench.look_as("the pier", typed);
    assert_eq!(lines(&found), ["> /review [the pier]"]);
}

#[test]
fn a_search_goes_on_past_what_is_not_there_and_ends_once_it_is_given_up() {
    let bench = Bench::new("sessions-ends");
    let gone = Place {
        session: "gone".into(),
        ..place(1)
    };
    let request = Request {
        words: Words::of("lantern").unwrap(),
        places: vec![gone, place(2), place(3), place(4)],
    };
    let given_up = AtomicBool::new(false);
    let mut found = Vec::new();
    let missed = bench.library.look(&request, EPOCH, &given_up, |hits| {
        assert_eq!(hits.len(), 3, "the last ones, and no more");
        found.push(hits[0].thread.0);
        given_up.store(found.len() == 2, Ordering::Relaxed);
    });
    assert_eq!(found, [2, 3]);
    assert_eq!(missed, [ThreadId(1)]);
}

#[test]
fn words_are_found_only_where_the_thread_shows_them_together() {
    let bench = Bench::new("sessions-borders");
    let code = "First run this:\n\n```sh\nmake all\n```\n\nThen that.";
    bench.add(says("e1", LAST, "assistant", code));
    bench.add(json!({
        "type": "message", "id": "e2", "parentId": "e1", "message": {
            "role": "toolResult", "toolCallId": "c", "toolName": "ask", "timestamp": EPOCH + 9,
            "content": [], "details": { "answers": [
                { "name": "c", "question": "Which hull?", "answer": "Red\nand green" },
            ] },
        },
    }));
    for apart in [
        "this: make",
        "all then",
        "hull? red",
        "green which",
        "red and",
    ] {
        assert!(
            bench.look(apart).iter().all(|hit| !hit.words.contains(' ')),
            "{apart}"
        );
    }
    assert_eq!(lines(&bench.look("make all")), ["[make all]"]);
    assert_eq!(lines(&bench.look("red, and")), ["> [Red, and] green"]);
}

#[test]
fn a_clock_that_is_set_moves_what_was_read_before() {
    let bench = Bench::new("sessions-clock");
    let request = Request {
        words: Words::of("the lantern room").unwrap(),
        places: vec![place(1)],
    };
    let at = |epoch| {
        let mut at = None;
        let given_up = AtomicBool::new(false);
        let tell = |hits: Vec<Hit>| at = Some(hits[0].at);
        bench.library.look(&request, epoch, &given_up, tell);
        at.expect("it is found")
    };
    let before = at(EPOCH);
    assert_eq!(at(EPOCH + 60_000), before - 60_000);
}
