//! Finding words: with the strip in a thread, and in what was said in all of
//! them.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{AUDIO, FRAME, app, chunk, drawn, result, send};
use super::chat::open;
use super::folder::wait_for_git;
use super::{bounds, count, gone, seconds, start_on};
use crate::omp::process::Line;
use crate::storage::WORK_KEY;
use crate::testing::{Fake, Folder};

const FIELD: &str = "label:Find in the thread";
/// A session OMP kept ([`crate::omp`] has what is read of it).
const KEPT: &str = include_str!("../../omp/tests/session.jsonl");
const ID: &str = "01a2aa6e-c444-7712-84f7-2cd6231657d8";

/// Whether what `selector` finds is between the tabs and the message box.
fn in_sight(app: &Headless, selector: &str) -> bool {
    let top = bounds(app, FIELD).origin.y.0;
    let end = bounds(app, "label:Message").origin.y.0;
    (top..end).contains(&bounds(app, selector).origin.y.0)
}

#[test]
fn the_strip_goes_through_what_it_finds_folded_away_or_not() {
    // Sixty turns, each with a step that is folded away.
    let mut app = open(&[8]);
    app.wait_for("label:/^Worked for/").unwrap();
    app.press_key("ctrl+f").unwrap();
    app.wait_for(FIELD).unwrap();
    app.type_text(FIELD, "ROUND values").unwrap();
    app.wait_for("text:1 of 1").unwrap();
    app.clear(FIELD).unwrap();
    app.type_text(FIELD, "callback.ts").unwrap();
    app.wait_for("text:61 of 61").unwrap();
    let row = "label:Read src/auth/callback.ts";
    app.wait_for(row).unwrap();
    // Only the turn it is in is unfolded.
    seconds(&mut app, 1);
    assert_eq!(count(&app, row), 1);
    assert!(in_sight(&app, row));

    // Past the last comes the first, all the way up.
    app.submit(FIELD).unwrap();
    app.wait_for("text:1 of 61").unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    app.wait_for(row).unwrap();
    seconds(&mut app, 1);
    assert_eq!(count(&app, row), 1);
    assert!(in_sight(&app, row));
    app.press("label:Find the next one").unwrap();
    app.wait_for("text:2 of 61").unwrap();
    app.press("label:Find the one before").unwrap();
    app.wait_for("text:1 of 61").unwrap();

    app.clear(FIELD).unwrap();
    app.type_text(FIELD, "no such words").unwrap();
    app.wait_for("text:Not found").unwrap();
    app.press_key("escape").unwrap();
    gone(&mut app, FIELD);
}

#[test]
fn a_thread_that_streams_draws_no_more_while_words_are_looked_for_in_it() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "How does this work?");
    fake.says(chunk("The decoder fills a ring"));
    app.wait_for("text:/The decoder fills/").unwrap();
    app.press_key("ctrl+f").unwrap();
    app.type_text(FIELD, "sink").unwrap();
    app.wait_for("text:Not found").unwrap();
    seconds(&mut app, 1);

    let sizes: Arc<Mutex<Vec<usize>>> = Arc::default();
    let seen = sizes.clone();
    app.observe(move |_, batch| {
        let mut drawn: Vec<_> = batch.items.iter().filter_map(drawn).collect();
        drawn.sort_unstable();
        drawn.dedup();
        if !drawn.is_empty() {
            seen.lock().unwrap().push(drawn.len());
        }
    });
    for _ in 0..60 {
        fake.says(chunk(" and the callback empties it"));
        app.run_for(FRAME).unwrap();
    }
    let mut sizes = std::mem::take(&mut *sizes.lock().unwrap());
    sizes.sort_unstable();
    let usual = sizes[sizes.len() / 2];
    assert!(usual <= 4, "a chunk draws {usual} views");

    // It is counted as it comes, and nobody is taken there.
    fake.says(chunk(" into the si"));
    fake.says(chunk("nk"));
    app.wait_for("text:1 found").unwrap();
    assert!(!app.shows("Jump to latest"));
    // Gone to where it is in sight already, the text is followed on.
    app.submit(FIELD).unwrap();
    app.wait_for("text:1 of 1").unwrap();
    for at in 0..60 {
        fake.says(chunk(&format!("\n\nLine {at}")));
        app.run_for(FRAME).unwrap();
    }
    seconds(&mut app, 1);
    assert!(!app.shows("Jump to latest"));
    app.submit(FIELD).unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    fake.says(chunk("\n\nMore"));
    seconds(&mut app, 1);
    assert!(
        app.shows("Jump to latest"),
        "nor is it taken away from there"
    );
    fake.says(result(&prompt));
    seconds(&mut app, 1);
    assert!(app.shows("Jump to latest"));
}

/// The app with that session as a thread of its own, archived or not, and the
/// folder it is kept in.
fn kept(name: &str, archived: bool) -> (Headless, Arc<Fake>, Folder) {
    kept_as(name, archived, KEPT)
}

fn kept_as(name: &str, archived: bool, kept: &str) -> (Headless, Arc<Fake>, Folder) {
    let folder = Folder::new(name, &[(&format!("-app/2026_{ID}.jsonl"), kept)]);
    let fake = Arc::new(Fake::default());
    *fake.sessions.lock().unwrap() = folder.to_path_buf();
    let threads = json!([thread(1, "Tokens", "omp", ID, archived)]);
    (start_kept(&fake, &threads), fake, folder)
}

fn thread(id: u32, title: &str, agent: &str, session: &str, archived: bool) -> Value {
    json!({
        "id": id, "title": title, "project": 0, "profile": 0, "agent": agent,
        "model": "acme/one", "effort": "low", "permission": "full", "session": session,
        "changed_at": 1_798_155_825_000_i64, "archived": archived,
    })
}

/// The app with these threads kept.
fn start_kept(fake: &Arc<Fake>, threads: &Value) -> Headless {
    let work = json!({
        "projects": [{ "id": 0, "folder": "/home/me/app" }],
        "threads": threads,
        "next_thread": 9,
    });
    let storage = MemoryStorage::new([(WORK_KEY.to_owned(), work.to_string())]);
    start_on(storage, fake.clone(), true)
}

#[test]
fn what_was_said_is_found_in_a_thread_nobody_read_yet_and_opens_there() {
    for (name, archived) in [("found-unread", false), ("found-archived", true)] {
        let (mut app, fake, _folder) = kept(name, archived);
        let search = "label:Search threads";
        // Its title is found at once, and what was said a little later.
        app.type_text(search, "check the working").unwrap();
        let hit = "label:/^Tokens: Next, I'll check/";
        app.wait_for(hit).unwrap();
        gone(&mut app, "text:Searching\u{2026}");
        assert_eq!(count(&app, "text:/^Archived/"), usize::from(archived));
        assert_eq!(fake.started(), 0, "no agent is needed for that");

        app.press(hit).unwrap();
        app.wait_for("role:tab >> text:Tokens").unwrap();
        gone(&mut app, "label:Threads found");
        // Its file tells the past. It is in the work of a turn, which unfolds.
        app.wait_for("text:1 of 1").unwrap();
        app.wait_for("label:Ran git status").unwrap();
        seconds(&mut app, 1);
        assert!(in_sight(&app, "label:Ran git status"));
        assert_eq!(
            app.screen().input_text(FIELD).unwrap(),
            Some("check the working")
        );
        app.wait_for("label:Collapse app").unwrap();
        assert_eq!(count(&app, "label:Tokens"), 1, "it is in the lists");
    }
}

#[test]
fn a_search_that_nothing_was_said_of_ends() {
    let (mut app, _, _folder) = kept("found-nothing", false);
    let search = "label:Search threads";
    app.type_text(search, "zeppelin").unwrap();
    gone(&mut app, "text:Searching\u{2026}");
    // Under the search, and in the sidebar.
    app.wait_for("text:No threads found.").unwrap();
    app.clear(search).unwrap();
    app.type_text(search, "lantern").unwrap();
    app.wait_for("label:/^Tokens: .*lantern/").unwrap();
    app.press_key("escape").unwrap();
    gone(&mut app, "label:Threads found");
}

#[test]
fn a_thread_that_is_read_has_no_agent_until_something_is_typed_to_it() {
    let (mut app, fake, _folder) = kept("found-read", false);
    app.press("label:/^Tokens/").unwrap();
    app.wait_for("label:/^Worked for/").unwrap();
    seconds(&mut app, 2);
    assert_eq!(fake.started(), 0);
    // It is there by the time that is sent.
    app.type_text("label:Message", "G").unwrap();
    wait_for_git(&mut app, "its agent", |_| fake.started() == 1);
    assert!(fake.args().ends_with(&format!("--session-id {ID}")));
    fake.is_ready("acme/one");
    app.type_text("label:Message", "o on").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("text:Go on").unwrap();
    assert_eq!(fake.started(), 1);
    let told = fake.told();
    let asks = |of: &Line| matches!(of, Line::Json(line) if line["type"] == "get_entries");
    assert!(!told.iter().any(asks));
    let sent = |of: &Line| matches!(of, Line::Prompt { text, .. } if text == "Go on");
    assert!(told.iter().any(sent), "{told:?}");
}

/// A session that went back to an earlier message twice.
const WAYS: &str = include_str!("../../omp/tests/ways.jsonl");
const WAYS_ID: &str = "01a2ac8e-c6ff-735c-b044-e5766de6e4c5";

/// Looks at it as far as so many lines, has the rest there and types a letter:
/// what is on screen then.
fn read_in_parts(lines: usize) -> Vec<String> {
    let file = format!("-app/2026_{WAYS_ID}.jsonl");
    let first: String = WAYS.split_inclusive('\n').take(lines).collect();
    let folder = Folder::new(&format!("read-parts-{lines}"), &[(&file, &first)]);
    let fake = Arc::new(Fake::default());
    *fake.sessions.lock().unwrap() = folder.to_path_buf();
    let threads = json!([thread(1, "Ways", "omp", WAYS_ID, false)]);
    let mut app = start_kept(&fake, &threads);
    app.press("label:/^Ways/").unwrap();
    app.wait_for("label:Message").unwrap();
    seconds(&mut app, 1);
    let reads = "text:/^Opening the conversation/";
    wait_for_git(&mut app, "its past", |app| count(app, reads) == 0);
    std::fs::write(folder.join(&file), WAYS).unwrap();
    app.type_text("label:Message", "l").unwrap();
    // The file is read beside that.
    wait_for_git(&mut app, "its agent", |_| fake.started() == 1);
    seconds(&mut app, 1);
    wait_for_git(&mut app, "the rest", |app| count(app, reads) == 0);
    seconds(&mut app, 1);
    let texts = app.screen().texts();
    texts.into_iter().map(|text| text.to_string()).collect()
}

#[test]
fn what_another_program_did_with_a_thread_is_on_screen_as_something_is_typed() {
    let whole = read_in_parts(WAYS.lines().count());
    assert!(whole.iter().any(|text| text == "run sleep 1"), "{whole:?}");
    // In the middle of a turn, before a summary, and on ways that were left.
    for lines in [6, 12, 20, 27, 34, 38] {
        assert_eq!(read_in_parts(lines), whole, "as far as line {lines}");
    }
}

#[test]
fn a_message_that_was_not_taken_is_before_what_is_typed_as_all_is_read_anew() {
    let file = format!("-app/2026_{WAYS_ID}.jsonl");
    let first: String = WAYS.split_inclusive('\n').take(20).collect();
    let folder = Folder::new("read-not-taken", &[(&file, &first)]);
    let fake = Arc::new(Fake::default());
    *fake.sessions.lock().unwrap() = folder.to_path_buf();
    let threads = json!([thread(1, "Ways", "omp", WAYS_ID, false)]);
    let mut app = start_kept(&fake, &threads);
    app.press("label:/^Ways/").unwrap();
    app.wait_for("label:Message").unwrap();
    seconds(&mut app, 1);
    app.type_text("label:Message", "Go on").unwrap();
    app.submit("label:Message").unwrap();
    wait_for_git(&mut app, "its agent", |_| fake.started() == 1);
    // It goes on with that session.
    fake.says(json!({
        "type": "response", "id": "state", "command": "get_state", "success": true,
        "data": { "sessionId": WAYS_ID, "model": { "provider": "acme", "id": "one" } },
    }));
    let told = RefCell::new(Vec::new());
    wait_for_git(&mut app, "the message", |_| {
        told.borrow_mut().extend(fake.told());
        Fake::prompt(&told.borrow()).is_some()
    });
    let prompt = Fake::prompt(&told.borrow());
    let refused = json!({ "type": "response", "id": prompt, "success": false, "error": "No key." });
    fake.says(refused);
    app.wait_for("text:/No key/").unwrap();
    fake.is_gone(0, "");
    // One that ends is not started again with every letter.
    seconds(&mut app, 61);
    std::fs::write(folder.join(&file), WAYS).unwrap();
    app.type_text("label:Message", "l").unwrap();
    wait_for_git(&mut app, "another", |_| fake.started() == 2);
    app.type_text("label:Message", "m").unwrap();
    seconds(&mut app, 1);
    let typed = app.screen().input_text("label:Message").unwrap();
    assert_eq!(typed, Some("Go on\n\nlm"));
}

/// Where the words begin that were gone to: what marks that has no width.
fn place(app: &Headless) -> Point<Points> {
    let nodes = app.screen().layout_nodes();
    let mut marks = nodes.iter().map(|node| node.bounds);
    let mark = marks.find(|at| at.size.width.0 == 0.0 && at.size.height.0 == 1.0);
    mark.expect("something was gone to").origin
}

#[test]
fn words_deep_in_a_long_message_are_in_sight_as_the_thread_opens() {
    let long: Vec<String> = (0..300).map(|at| format!("Paragraph {at}.")).collect();
    let long = serde_json::to_string(&long.join("\n\n")).unwrap();
    let session = KEPT.replace("\"Copper it is.\"", &long);
    for (name, words) in [
        ("found-deep", "Paragraph 200."),
        ("found-far", "Paragraph 120."),
    ] {
        let (mut app, _, _folder) = kept_as(name, false, &session);
        app.type_text("label:Search threads", words).unwrap();
        let hit = format!("label:/^Tokens: {words}/");
        app.wait_for(&hit).unwrap();
        app.press(&hit).unwrap();
        app.wait_for("text:1 of 1").unwrap();
        seconds(&mut app, 2);
        let (top, end) = (bounds(&app, FIELD), bounds(&app, "label:Message"));
        let at = place(&app).y;
        assert!(
            top.origin.y < at && at < end.origin.y,
            "{words} is at {at:?}"
        );
    }
}

#[test]
fn words_far_into_a_line_of_code_come_into_sight() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Show it");
    let line = format!("{} walrus {}", "a".repeat(300), "b".repeat(300));
    fake.says(chunk(&format!("```js\n{line}\n```\n")));
    fake.says(result(&prompt));
    app.wait_for("label:Copy").unwrap();
    app.press_key("ctrl+f").unwrap();
    app.type_text(FIELD, "walrus").unwrap();
    app.wait_for("text:1 of 1").unwrap();
    seconds(&mut app, 1);
    let copy = bounds(
        &app,
        &format!("label:Copy >> nth={}", count(&app, "label:Copy") - 1),
    );
    let room = copy.origin.x.0 + copy.size.width.0 - place(&app).x.0;
    assert!(room > 100.0, "there is room for {room} of the word");
}

#[test]
fn conversations_of_every_agent_are_found_and_the_missing_ones_told_of() {
    let folder = Folder::new(
        "found-pi",
        &[(
            "--app--/2026_p1.jsonl",
            &format!(
                "{}\n{}\n",
                r#"{"type":"session","version":3,"id":"p1"}"#,
                r#"{"type":"message","id":"a","parentId":null,"timestamp":"2026-12-24T23:43:58.313Z","message":{"role":"user","timestamp":1798155838310,"content":[{"type":"text","text":"Say hello to Bob in three words, nothing else."}]}}"#,
            ),
        )],
    );
    let pi = Arc::new(Fake::default());
    *pi.sessions.lock().unwrap() = folder.to_path_buf();
    let fake = Arc::new(Fake::beside(pi));
    let threads = json!([
        thread(1, "Tokens", "omp", ID, false),
        thread(2, "Bob", "pi", "p1", false),
    ]);
    let mut app = start_kept(&fake, &threads);
    app.type_text("label:Search threads", "hello to bob")
        .unwrap();
    app.wait_for("label:/^Bob: Say hello to Bob/").unwrap();
    app.wait_for("text:1 conversation could not be read.")
        .unwrap();
}

#[test]
fn what_is_found_in_a_long_message_unfolds_it_and_is_marked_in_its_pieces() {
    let (mut app, fake) = app(false);
    let mut lines: Vec<String> = (1..=90).map(|at| format!("line {at}")).collect();
    lines[1] = "a walrus".to_owned();
    lines[49] = "the second walrus".to_owned();
    lines[88] = "the last walrus".to_owned();
    let prompt = send(&mut app, &fake, AUDIO, &lines.join("\n"));
    fake.says(chunk("No walrus here."));
    fake.says(result(&prompt));
    let more = "label:/more lines$/";
    app.wait_for(more).unwrap();
    app.press_key("ctrl+f").unwrap();
    app.type_text(FIELD, "walrus").unwrap();
    app.wait_for("text:4 of 4").unwrap();
    // It is folded still, with the marks in how it begins and ends.
    assert!(!app.shows("second walrus"));
    for marked in ["text:/a walrus/", "text:/the last walrus/"] {
        app.wait_for(marked).unwrap();
    }
    for at in [3, 2, 1] {
        app.press("label:Find the one before").unwrap();
        app.wait_for(&format!("text:{at} of 4")).unwrap();
        app.wait_for("text:/the second .?walrus/").unwrap();
        seconds(&mut app, 1);
        let at = place(&app).y;
        let (top, end) = (bounds(&app, FIELD), bounds(&app, "label:Message"));
        assert!(top.origin.y < at && at < end.origin.y, "it is at {at:?}");
    }
    app.press("label:Find the one before").unwrap();
    app.wait_for("text:4 of 4").unwrap();
    gone(&mut app, "text:/the second .?walrus/");
}
