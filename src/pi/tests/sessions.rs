//! What is read of the files Pi keeps its conversations in: what it told of a
//! real session, which is what is in the file of it.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::pi::sessions::{folder_in, within};
use crate::search::{Keeper, Said};
use crate::testing::Folder;

const ID: &str = "01a2aa70-9f31-7c55-b1c1-0c2f4d1a7e10";

/// The file of the session, as Pi has it.
fn file() -> String {
    let told = include_str!("session.jsonl").lines().last().unwrap();
    let told: Value = serde_json::from_str(told).unwrap();
    let mut lines = vec![json!({ "type": "session", "version": 3, "id": ID }).to_string()];
    let entries = told["said"]["data"]["entries"].as_array().unwrap();
    lines.extend(entries.iter().map(Value::to_string));
    lines.join("\n") + "\n"
}

fn read(name: &str, path: &str) -> Vec<Said> {
    let folder = Folder::new(name, &[(path, &file())]);
    let keeper = within(folder.to_path_buf());
    let files = keeper.files();
    assert_eq!(files.len(), 1);
    keeper.read(&files[ID]).unwrap()
}

#[test]
fn what_was_said_is_read_and_nothing_else_that_is_kept() {
    let said = read(
        "pi-said",
        &format!("--app--/2026-12-24T23-43-58-290Z_{ID}.jsonl"),
    );
    let begins = |said: &Said| {
        let text: String = said.text.chars().take(20).collect();
        format!("{}{text}", if said.users { "> " } else { "" })
    };
    assert_eq!(
        said.iter().map(begins).collect::<Vec<_>>(),
        [
            "> Do this step by step",
            "I am done.",
            "> Run `echo hi; sleep ",
            "> Count from one to th",
            "one, two, three, fou",
            "> Say hello to Bob in ",
            "Hello there, Bob.",
            "> Say only the word bl",
            "blue",
        ]
    );
    assert_eq!(said[0].at, 1_798_155_838_310, "by the clock");
    // Told of a folder of its own, Pi has no folders in it.
    assert_eq!(read("pi-flat", &format!("2026_{ID}.jsonl")), said);
}

#[test]
fn its_folder_is_where_pi_itself_would_look() {
    let home = Folder::new(
        "pi-home",
        &[("own/settings.json", r#"{"sessionDir":"~/kept"}"#)],
    );
    let home: &Path = &home;
    let own = home.join("own").to_string_lossy().into_owned();
    let of = |set: &[(&str, &str)]| {
        let set: HashMap<_, _> = set.iter().copied().collect();
        folder_in(home, |name| set.get(name).map(|value| (*value).to_owned()))
    };
    let (agent, sessions) = ("PI_CODING_AGENT_DIR", "PI_CODING_AGENT_SESSION_DIR");
    assert_eq!(of(&[]), home.join(".pi/agent/sessions"));
    assert_eq!(
        of(&[(agent, "~/other"), (sessions, "")]),
        home.join("other/sessions")
    );
    assert_eq!(of(&[(agent, &own)]), home.join("kept"));
    let all = if cfg!(windows) { "C:/all" } else { "/all" };
    assert_eq!(of(&[(agent, &own), (sessions, all)]), Path::new(all));
    // It would be another one in each folder that Pi runs in.
    assert_eq!(of(&[(sessions, "here")]), home.join(".pi/agent/sessions"));
}
