//! That the file of a session tells what Pi does of it ([`crate::kept`]).

use serde_json::{Value, json};

use crate::agent::Agent;
use crate::kept;
use crate::pi::{history, sessions};
use crate::search::Keeper;
use crate::testing::{Folder, replay};

const FOLDER: &str = "/home/me/app";

fn read(name: &str, text: &str) -> Result<Value, String> {
    let folder = Folder::new(name, &[("--app--/2026_s.jsonl", text)]);
    let files = sessions::within(folder.to_path_buf()).files();
    kept::read(&files, &sessions::FORMAT, "s", FOLDER)
}

#[test]
fn a_file_tells_of_all_just_what_pi_answers() {
    let answer = |session: &str| {
        let last: Value = serde_json::from_str(session.lines().last().unwrap()).unwrap();
        last["said"]["data"].clone()
    };
    let of = |kept: &str| serde_json::from_str(kept).unwrap();
    for (name, answer) in [
        ("session", answer(include_str!("session.jsonl"))),
        ("steered", answer(include_str!("steered.jsonl"))),
        // Summed up in the middle of a turn.
        ("room", answer(include_str!("room.jsonl"))),
        ("costs", of(include_str!("kept/costs.json"))),
        ("cut-off", of(include_str!("kept/cut_off.json"))),
        ("retry", of(include_str!("kept/retry.json"))),
        ("script", of(include_str!("kept/script.json"))),
    ] {
        let kept = read(
            &format!("pi-kept-{name}"),
            &kept::file_of(&answer, "s", FOLDER),
        )
        .unwrap();
        let told = |kept: &Value| {
            let mut last = 0;
            history::past(kept, FOLDER, 0, || {
                last += 1;
                last
            })
        };
        assert_eq!(kept["leafId"], answer["leafId"], "{name}");
        assert_eq!(told(&kept), told(&answer), "{name}");
    }
}

#[test]
fn a_session_is_called_what_it_was_named_last() {
    let named = |id: &str, name: &str| json!({ "type": "session_info", "id": id, "name": name });
    let answer = json!({ "entries": [named("a", "One"), named("b", "Two")] });
    let kept = read("pi-kept-named", &kept::file_of(&answer, "s", FOLDER)).unwrap();
    assert_eq!(kept["title"], "Two");
}

#[test]
fn pi_goes_on_with_a_session_only_in_its_folder() {
    let text = kept::file_of(&json!({ "entries": [] }), "s", FOLDER);
    assert!(read("pi-kept-here", &text).is_ok());
    let elsewhere = text.replace(FOLDER, "/home/me/other");
    assert!(read("pi-kept-elsewhere", &elsewhere).is_err());
}

#[test]
fn one_that_another_program_went_on_with_is_as_after_a_start_of_the_app() {
    let recorded = |session: &str| {
        let last: Value = serde_json::from_str(session.lines().last().unwrap()).unwrap();
        last["said"]["data"].clone()
    };
    let of = |kept: &str| serde_json::from_str(kept).unwrap();
    for (name, answer) in [
        ("session", recorded(include_str!("session.jsonl"))),
        ("steered", recorded(include_str!("steered.jsonl"))),
        ("room", recorded(include_str!("room.jsonl"))),
        ("costs", of(include_str!("kept/costs.json"))),
        ("cut-off", of(include_str!("kept/cut_off.json"))),
        ("retry", of(include_str!("kept/retry.json"))),
        ("script", of(include_str!("kept/script.json"))),
    ] {
        let id = format!("pi-{name}");
        let text = kept::file_of(&answer, &id, FOLDER);
        let lines = text.lines().count();
        let anew = replay::go_on_from(Agent::Pi, (&id, FOLDER), &text, 0..lines);
        assert_eq!(anew.checked, lines, "{name}: {anew:?}");
        assert!(anew.differs.is_empty(), "{name}: {anew:?}");
    }
}
