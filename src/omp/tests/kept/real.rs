//! That the OMP on this computer reads the files as this app does, in a home of
//! its own: `cargo test -- --ignored the_real_omp`. An update of OMP may have a
//! session be somewhere else than is known here.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use super::*;
use crate::omp::process::{Ends, Frame, Line, Programs};
use crate::omp::skills::tests::real::Home;

/// What it answers to `get_entries` of the session.
fn answer(omp: &dyn Programs, folder: &Path, session: &str) -> Value {
    let args = [
        "--mode",
        "rpc-ui",
        "--no-extensions",
        "--session-id",
        session,
    ];
    let (says, heard) = channel();
    let heard_from = Box::new(move |frame| drop(says.send(frame)));
    let args = args.map(str::to_owned);
    let process = omp.start(folder.to_str().unwrap(), &args, &[], Ends::Soon, heard_from);
    let process = process.unwrap();
    process.send(Line::Json(json!({ "id": "past", "type": "get_entries" })));
    loop {
        match heard.recv_timeout(Duration::from_secs(30)).unwrap() {
            Frame::Said(mut said) if said["id"] == "past" => return said["data"].take(),
            Frame::Said(_) => {}
            Frame::Gone(why) => panic!("{why}"),
        }
    }
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_tells_of_a_session_what_its_file_does() {
    for (name, session, text) in [
        ("whole", WAYS_ID, WAYS.to_owned()),
        ("title", WAYS_ID, first(42, WAYS)),
        ("room", WAYS_ID, first(16, WAYS)),
        ("cut", CUT_ID, CUT.to_owned()),
        ("killed", CUT_ID, first(12, CUT)),
    ] {
        let home = Home::new(&format!("kept-{name}"));
        let folder = home.at.join("harbor");
        let text = text.replace(FOLDER, folder.to_str().unwrap());
        let kept = read(&format!("kept-real-{name}"), session, &text);
        let models = r#"{"providers":{"here":{"baseUrl":"http://127.0.0.1:9/v1","apiKey":"none",
            "api":"openai-completions","models":[{"id":"small"}]}}}"#;
        let file = format!("sessions/-harbor/2026-12-25T09-36-05-000Z_{session}.jsonl");
        for (at, text) in [("models.yml", models), (&file, &text)] {
            let at = home.at.join("home/.omp/agent").join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        let answer = answer(&home.omp, &folder, session);
        match kept {
            Ok(kept) => assert_eq!(told(&kept), told(&answer), "{name}"),
            Err(_) => {
                // It wrote down what came of the turn that was cut.
                assert_eq!(name, "cut");
                assert!(told(&answer).contains("Previous OMP process exited"));
            }
        }
    }
}
