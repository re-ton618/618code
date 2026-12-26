//! That the file of a session tells what OMP does of it, and that OMP is asked
//! where it may not ([`crate::kept`]). The sessions here are real ones of 19.8,
//! without what no past is told of and what nobody looks at.

#[cfg(unix)]
mod real;

use serde_json::{Value, json};

use crate::agent::{Agent, Event, Past, TurnOutcome};
use crate::kept;
use crate::omp::{history, sessions};
use crate::search::Keeper;
use crate::testing::{Folder, replay};

/// One that went back to an earlier message twice, once with a summary of what it
/// left, and was summed up as a whole, was asked something and answered. A title
/// was written for it after the turn it was asked in.
const WAYS: &str = include_str!("ways.jsonl");
const WAYS_ID: &str = "01a2ac8e-c6ff-735c-b044-e5766de6e4c5";
/// One whose process was ended as a command ran.
const CUT: &str = include_str!("cut.jsonl");
const CUT_ID: &str = "01a2ac8e-3823-747b-aa30-d35420b06d14";
const FOLDER: &str = "/home/me/app";
const FOUND_ID: &str = "01a2aa6e-c444-7712-84f7-2cd6231657d8";

/// What is read of these files of `session`, each by its name.
fn read_in(name: &str, session: &str, files: &[(&str, &str)]) -> Result<Value, String> {
    let folder = Folder::new(name, files);
    let files = sessions::within(folder.to_path_buf()).files();
    kept::read(&files, &sessions::FORMAT, session, FOLDER)
}

/// The same of the one file it has.
fn read(name: &str, session: &str, text: &str) -> Result<Value, String> {
    let file = format!("-app/2026-12-25T09-36-05-000Z_{session}.jsonl");
    read_in(name, session, &[(&file, text)])
}

/// The first `lines` of it.
fn first(lines: usize, of: &str) -> String {
    let lines = of.lines().take(lines);
    lines.map(|line| format!("{line}\n")).collect()
}

/// All that is told of a session, the calls nothing came of and what woke it
/// among it.
fn told(kept: &Value) -> String {
    let mut last = 0;
    let told = history::past(history::branch(kept), FOLDER, 0, || {
        last += 1;
        last
    });
    let open = told.open.iter().map(|(id, called)| (id, called.call.0));
    let open: std::collections::BTreeMap<_, _> = open.collect();
    format!("{:#?} {open:?} {:?}", told.past, told.woken)
}

/// What the user said in it.
fn said(kept: &Value) -> Vec<String> {
    let past = history::past(history::branch(kept), FOLDER, 0, || 0).past;
    let said = past.into_iter().filter_map(|of| match of {
        Past::Prompt { text, .. } => Some(text.to_string()),
        Past::Answered { answer, .. } => Some(format!("= {answer}")),
        Past::Event { .. } => None,
    });
    said.collect()
}

#[test]
fn a_file_tells_of_all_just_what_omp_answers() {
    // Steered, stopped, woken by what it left running, and with a skill.
    for (name, session) in [
        ("steered", include_str!("steered.jsonl")),
        ("figures", include_str!("figures.jsonl")),
    ] {
        let last: Value = serde_json::from_str(session.lines().last().unwrap()).unwrap();
        let answer = &last["said"]["data"];
        let kept = read(
            &format!("kept-{name}"),
            "s",
            &kept::file_of(answer, "s", FOLDER),
        )
        .unwrap();
        assert_eq!(kept["leafId"], answer["leafId"], "{name}");
        assert_eq!(told(&kept), told(answer), "{name}");
    }
}

#[test]
fn it_is_where_the_conversation_was_left_and_has_no_way_that_was_left() {
    let kept = read("kept-ways", WAYS_ID, WAYS).unwrap();
    let last = [
        "long one",
        "long two",
        "long three",
        "ask Which color?",
        "= Green",
        "Go another way.",
        "run sleep 1",
    ];
    assert_eq!(said(&kept), last);
    let past = told(&kept);
    assert_eq!(past.matches("MadeRoom(").count(), 1);
    assert_eq!(kept["title"], "Look at colors");

    // OMP notes what a title cost where it was asked for, which is not where the
    // conversation is by then: that is told of the last one.
    let kept = read("kept-ways-title", WAYS_ID, &first(42, WAYS)).unwrap();
    assert_eq!(kept["leafId"], "ae67a11c");
    assert_eq!(said(&kept), last);
}

#[test]
fn a_whole_line_without_its_end_is_there_and_one_that_is_still_written_is_waited_for() {
    let whole = WAYS.trim_end();
    let kept = read("kept-whole", WAYS_ID, whole).unwrap();
    assert_eq!(kept["entries"].as_array().unwrap().len(), 43);
    for less in [1, 40, 160] {
        let part = &whole[..whole.len() - less];
        assert!(read("kept-part", WAYS_ID, part).is_err(), "{less}");
    }
}

#[test]
fn omp_is_asked_what_a_file_does_not_surely_tell() {
    let line = |at: usize| WAYS.lines().nth(at).unwrap();
    let with = |more: Value| format!("{WAYS}{more}\n");
    let after = |kind: &str| json!({ "type": kind, "id": "e1", "parentId": "f30b57db" });
    let mut lost = after("sampling_change");
    lost["activeLeafId"] = "gone".into();
    let mut emptied = after("sampling_change");
    emptied["activeLeafId"] = Value::Null;
    for (name, text, asked) in [
        ("later-entry", with(after("moved_on")), true),
        ("no-entry", with(Value::Null), true),
        ("label", with(after("label")), false),
        ("lost-leaf", with(lost), true),
        ("no-leaf", with(emptied), false),
        (
            "no-line",
            WAYS.replacen("{\"type\":\"model", "{type:", 1),
            true,
        ),
        (
            "later-file",
            WAYS.replace("\"version\":3", "\"version\":4"),
            true,
        ),
        ("another", WAYS.replace(WAYS_ID, "other"), true),
        ("no-header", WAYS.replace(line(1), ""), true),
        ("nothing", String::new(), true),
    ] {
        let kept = read(&format!("kept-{name}"), WAYS_ID, &text);
        assert_eq!(kept.is_err(), asked, "{name}: {:?}", kept.err());
    }
    assert!(read("kept-none", "none", WAYS).is_err());
}

#[test]
fn a_session_that_went_on_in_another_file_is_asked_for() {
    let header = |of: &str| {
        let slot = WAYS.lines().next().unwrap();
        let header = json!({
            "type": "session", "version": 3, "id": "next", "cwd": FOLDER,
            "parentSession": of, "continuationOf": of,
        });
        format!("{slot}\n{header}\n")
    };
    let this = format!("-app/2026-12-25T09-36-05-000Z_{WAYS_ID}.jsonl");
    for (other, of, asked) in [
        ("-app/2026-12-25T10-00-00-000Z_next.jsonl", WAYS_ID, true),
        ("-app/2026-12-25T10-00-00-000Z_next.jsonl", CUT_ID, false),
        // Nothing goes on with what is not there yet.
        ("-app/2026-12-25T09-00-00-000Z_next.jsonl", WAYS_ID, false),
    ] {
        let files = [(&*this, WAYS), (other, &*header(of))];
        let kept = read_in("kept-went-on", WAYS_ID, &files);
        assert_eq!(kept.is_err(), asked, "{other} {of}");
    }
}

#[test]
fn omp_is_asked_where_it_first_writes_down_that_a_turn_was_cut() {
    assert!(read("kept-cut", CUT_ID, CUT).is_err());
    // As the app's own end leaves one, and once OMP did that: the call has its
    // result, and the turn its end.
    let mended = concat!(
        r#"{"type":"message","id":"e1","parentId":"ed57945e","timestamp":"2026-12-25T09:35:34.501Z","message":{"role":"toolResult","toolCallId":"call_191331823_0","toolName":"bash","content":[{"type":"text","text":"Previous OMP process exited before this tool returned; its outcome is unknown."}],"isError":true,"timestamp":1798191334500}}"#,
        "\n",
        r#"{"type":"message","id":"e2","parentId":"e1","timestamp":"2026-12-25T09:35:34.501Z","message":{"role":"assistant","content":[],"stopReason":"aborted","errorMessage":"Previous OMP process exited before completing the turn.","timestamp":1798191334400}}"#,
        "\n",
    );
    let kept = read("kept-mended", CUT_ID, &format!("{CUT}{mended}")).unwrap();
    assert_eq!(said(&kept), ["Hello", "run sleep 20"]);
    // One that ended well since, without a word to it, wrote down nothing.
    let ended = r#"{"type":"custom","customType":"session_exit","data":{"kind":"normal"},"id":"e3","parentId":"ed57945e"}"#;
    assert!(read("kept-ended", CUT_ID, &format!("{CUT}{ended}\n")).is_err());
    // One that was killed noted nothing, and OMP adds nothing to it.
    let kept = read("kept-killed", CUT_ID, &first(12, CUT)).unwrap();
    let past = history::past(history::branch(&kept), FOLDER, 0, || 0);
    assert_eq!(past.open.len(), 1);
    let stopped = Event::TurnEnded(TurnOutcome::Stopped);
    assert!(matches!(past.past.last(), Some(Past::Event { event, .. }) if *event == stopped));
}

#[test]
fn one_that_another_program_went_on_with_is_as_after_a_start_of_the_app() {
    let recorded = |session: &str| {
        let last: Value = serde_json::from_str(session.lines().last().unwrap()).unwrap();
        kept::file_of(&last["said"]["data"], "s", FOLDER)
    };
    for (name, id, text) in [
        ("ways", WAYS_ID, WAYS.to_owned()),
        ("steered", "s", recorded(include_str!("steered.jsonl"))),
        ("figures", "s", recorded(include_str!("figures.jsonl"))),
        (
            "session",
            FOUND_ID,
            include_str!("session.jsonl").to_owned(),
        ),
        ("killed", CUT_ID, first(12, CUT)),
    ] {
        let lines = text.lines().count();
        let anew = replay::go_on_from(Agent::Omp, (id, FOLDER), &text, 1..lines);
        assert!(anew.checked > lines / 2, "{name}: {anew:?}");
        assert!(anew.differs.is_empty(), "{name}: {anew:?}");
    }
}
