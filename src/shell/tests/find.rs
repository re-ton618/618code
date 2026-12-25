//! Finding words: with the strip in a thread, and in what was said in all of
//! them.

use std::sync::{Arc, Mutex};

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{AUDIO, FRAME, app, chunk, drawn, result, send};
use super::chat::open;
use super::{bounds, count, gone, seconds, start_on};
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
    let work = json!({
        "projects": [{ "id": 0, "folder": "/home/me/app" }],
        "threads": [{
            "id": 1, "title": "Tokens", "project": 0, "profile": 0, "model": "acme/one",
            "effort": "low", "permission": "full", "session": ID,
            "changed_at": 1_798_155_825_000_i64, "archived": archived,
        }],
        "next_thread": 2,
    });
    let storage = MemoryStorage::new([(WORK_KEY.to_owned(), work.to_string())]);
    let app = start_on(storage, fake.clone(), true);
    (app, fake, folder)
}

/// What it tells of its past, as it is in that file.
fn past(kept: &str) -> Value {
    let lines = kept.lines().map(|line| serde_json::from_str(line).unwrap());
    let entries: Vec<Value> = lines.skip(2).collect();
    let leaf = entries.last().unwrap()["id"].clone();
    json!({
        "type": "response", "id": "past", "success": true,
        "data": { "leafId": leaf, "entries": entries },
    })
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
        app.wait_for("text:/^Opening the conversation/").unwrap();
        fake.is_ready("acme/one");
        fake.says(past(KEPT));
        // It is in the work of a turn, which unfolds.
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
        let (mut app, fake, _folder) = kept_as(name, false, &session);
        app.type_text("label:Search threads", words).unwrap();
        let hit = format!("label:/^Tokens: {words}/");
        app.wait_for(&hit).unwrap();
        app.press(&hit).unwrap();
        app.wait_for("text:/^Opening the conversation/").unwrap();
        fake.is_ready("acme/one");
        fake.says(past(&session));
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
