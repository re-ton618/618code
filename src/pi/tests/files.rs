//! That the file of a session tells what Pi does of it ([`crate::kept`]).

use serde_json::{Value, json};

use crate::kept;
use crate::pi::{history, sessions};
use crate::search::Keeper;
use crate::testing::Folder;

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
fn pi_goes_on_with_a_session_only_in_its_folder() {
    let text = kept::file_of(&json!({ "entries": [] }), "s", FOLDER);
    assert!(read("pi-kept-here", &text).is_ok());
    let elsewhere = text.replace(FOLDER, "/home/me/other");
    assert!(read("pi-kept-elsewhere", &elsewhere).is_err());
}
