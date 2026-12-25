//! Speaking a message, from the press to the words in the field, with a
//! stand-in for what hears it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{FRAME, app, drawn};
use super::{bounds, count, gone, seconds, start_on};
use crate::omp::process::Line;
use crate::storage::LAYOUT_KEY;
use crate::testing::Fake;

/// Until the last process is told `kind`: all of that.
pub(super) fn until_told(app: &mut Headless, fake: &Fake, kind: &str) -> Value {
    let found = RefCell::new(None);
    app.wait_until(kind, Duration::from_secs(5), |_| {
        if fake.started() == 0 {
            return false;
        }
        let mut told = fake.told().into_iter();
        *found.borrow_mut() = told.find_map(|line| match line {
            Line::Json(line) if line["type"] == kind => Some(line),
            _ => None,
        });
        found.borrow().is_some()
    })
    .unwrap();
    found.take().unwrap()
}

/// Presses the microphone, which opens; the id of the capture. The thread
/// works, so its composer is opened first.
pub(super) fn listen(app: &mut Headless, fake: &Fake) -> String {
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    app.press("label:Speak a message").unwrap();
    app.wait_for("text:/^Opening the microphone/").unwrap();
    let start = until_told(app, fake, "dictation_start");
    let id = start["captureId"].as_str().unwrap().to_owned();
    fake.says(json!({ "type": "dictation_state", "captureId": id, "state": "recording" }));
    app.wait_for("label:Stop listening").unwrap();
    id
}

#[test]
fn what_is_said_shows_over_the_field_and_ends_in_it() {
    let (mut app, fake) = app(false);
    let id = listen(&mut app, &fake);
    // The composer stays open while it listens, though nobody is in it.
    let field = bounds(&app, "label:Stop listening");
    app.hover("role:tab >> text:Fix login").unwrap();
    app.press_key("tab").unwrap();
    seconds(&mut app, 2);
    assert_eq!(bounds(&app, "label:Stop listening"), field);
    fake.says(json!({ "type": "dictation_transcript", "captureId": id, "text": "and so" }));
    app.wait_for("text:and so").unwrap();
    assert_eq!(app.screen().input_text("label:Message").unwrap(), Some(""));

    // Behind another tab the bar tells of it, and goes back to it.
    let unseen = "label:Listening elsewhere";
    assert_eq!(count(&app, unseen), 0);
    app.press("role:tab >> text:Agents").unwrap();
    app.wait_for(unseen).unwrap();
    app.press(unseen).unwrap();
    gone(&mut app, unseen);

    app.press("label:Stop listening").unwrap();
    until_told(&mut app, &fake, "dictation_stop");
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "And so on." }));
    app.wait_for("label:Speak a message").unwrap();
    assert_eq!(
        app.screen().input_text("label:Message").unwrap(),
        Some("And so on.")
    );
    gone(&mut app, "label:Discard");

    // Escape in the field gives the next one up.
    listen(&mut app, &fake);
    app.press_key("escape").unwrap();
    until_told(&mut app, &fake, "dictation_stop");
    app.wait_for("label:Speak a message").unwrap();
    assert_eq!(fake.started(), 1);
}

#[test]
fn how_loud_it_is_draws_nothing_but_its_bars() {
    let (mut app, fake) = app(false);
    let id = listen(&mut app, &fake);
    seconds(&mut app, 1);

    let batches: Arc<Mutex<Vec<HashSet<_>>>> = Arc::default();
    let seen = batches.clone();
    app.observe(move |_, batch| {
        let drawn: HashSet<_> = batch.items.iter().filter_map(drawn).collect();
        if !drawn.is_empty() {
            seen.lock().unwrap().push(drawn);
        }
    });
    let strip = bounds(&app, "label:Listening");
    for level in 0..20 {
        let level = f64::from(level % 7) / 10.0;
        fake.says(json!({ "type": "dictation_levels", "captureId": id, "level": level }));
        for _ in 0..6 {
            app.run_for(FRAME).unwrap();
        }
    }
    let batches = std::mem::take(&mut *batches.lock().unwrap());
    let inside: HashSet<_> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|node| {
            let (top, at) = (strip.origin.y.0, node.bounds.origin);
            (top..top + strip.size.height.0).contains(&at.y.0) && at.x.0 >= strip.origin.x.0
        })
        .map(|node| node.id)
        .collect();
    let far = batches
        .iter()
        .filter(|drawn| !drawn.is_subset(&inside))
        .count();
    assert!(batches.len() >= 15, "{} batches", batches.len());
    // The times on screen go on, once a second.
    assert!(far <= 3, "{far} of {} batches reach far", batches.len());
}

/// What is in the field.
fn typed(app: &Headless) -> String {
    let text = app.screen().input_text("label:Message").unwrap();
    text.unwrap().to_owned()
}

#[test]
fn words_that_come_while_one_types_or_composes_cost_nothing_of_either() {
    let (mut app, fake) = app(false);
    let id = listen(&mut app, &fake);
    let field = "label:Message";
    app.type_text(field, "typed").unwrap();
    app.compose(field, "ni").unwrap();
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "Spoken." }));
    seconds(&mut app, 3);
    // What is composed is the input method's until it is done.
    assert_eq!(typed(&app), "typed");
    app.compose(field, "").unwrap();
    seconds(&mut app, 1);
    assert_eq!(typed(&app), "typed Spoken.");

    // A key comes before the field has heard of the words.
    let id = listen(&mut app, &fake);
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "Again." }));
    app.type_text(field, "xy").unwrap();
    seconds(&mut app, 1);
    let whole = typed(&app);
    assert!(whole.contains("xy") && whole.contains("Again."), "{whole}");
}

#[test]
fn words_go_to_a_thread_whose_tab_is_behind_another() {
    let (mut app, fake) = app(false);
    let id = listen(&mut app, &fake);
    app.type_text("label:Message", "He said:").unwrap();
    app.press("role:tab >> text:Agents").unwrap();
    app.wait_for("label:Listening elsewhere").unwrap();
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "On." }));
    gone(&mut app, "label:Listening elsewhere");
    app.press("role:tab >> text:Fix login").unwrap();
    app.wait_for("label:Speak a message").unwrap();
    assert_eq!(typed(&app), "He said: On.");
}

#[test]
fn a_message_sent_as_one_speaks_goes_out_whole_and_leaves_the_field_empty() {
    let (mut app, fake) = app(false);
    let id = listen(&mut app, &fake);
    app.type_text("label:Message", "Then:").unwrap();
    app.submit("label:Message").unwrap();
    until_told(&mut app, &fake, "dictation_stop");
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "Go on." }));
    // The turn runs: it waits for the end of that.
    app.wait_for("text:Then: Go on.").unwrap();
    seconds(&mut app, 1);
    assert_eq!(typed(&app), "");
}

/// Two threads at rest, as `layout` has them, and none running.
fn at_rest(layout: &str) -> (Headless, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let layout = json!({ "windows": [{ "id": 0, "layout": layout, "focus": "thread-8",
        "sidebar": { "shown": false, "share": 0.18 } }] });
    let storage = MemoryStorage::new([(LAYOUT_KEY.to_owned(), layout.to_string())]);
    (start_on(storage, fake.clone(), false), fake)
}

/// Speaks `words` for the first of the threads in sight, and `meanwhile`
/// before they are there.
fn speak(app: &mut Headless, fake: &Fake, words: &str, meanwhile: impl FnOnce(&mut Headless)) {
    app.press("label:Speak a message >> nth=0").unwrap();
    let start = until_told(app, fake, "dictation_start");
    let id = &start["captureId"];
    fake.says(json!({ "type": "dictation_state", "captureId": id, "state": "recording" }));
    app.wait_for("label:Stop listening").unwrap();
    meanwhile(app);
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": words }));
    seconds(app, 1);
}

fn field_of(app: &Headless, field: usize) -> String {
    let field = format!("label:Message >> nth={field}");
    app.screen()
        .input_text(&field)
        .unwrap()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn enter_sends_what_is_in_the_field_it_is_pressed_in() {
    let (mut app, fake) = at_rest("h(t(thread-8*):600,t(thread-11*):600)");
    speak(&mut app, &fake, "For the first.", |app| {
        app.type_text("label:Message >> nth=1", "for the second")
            .unwrap();
    });
    app.press_key("enter").unwrap();
    seconds(&mut app, 1);
    assert_eq!(
        [field_of(&app, 0), field_of(&app, 1)],
        ["For the first.", ""]
    );

    // A tab that was hidden and is back is in nobody's hands.
    let (mut app, _) = at_rest("h(t(thread-8*,thread-11))");
    app.type_text("label:Message", "Half a dra").unwrap();
    for _ in 0..2 {
        app.press_key("ctrl+tab").unwrap();
        seconds(&mut app, 1);
    }
    app.type_text("label:Search threads", "zz").unwrap();
    app.press_key("enter").unwrap();
    seconds(&mut app, 1);
    assert_eq!(field_of(&app, 0), "Half a dra");
}

#[test]
fn a_message_that_is_only_spoken_leaves_the_field_as_it_goes_out() {
    let (mut app, fake) = at_rest("h(t(thread-8*))");
    speak(&mut app, &fake, "Go on.", |app| {
        app.press_key("enter").unwrap();
    });
    app.wait_for("label:Working").unwrap();
    app.wait_for("text:Go on.").unwrap();
    assert_eq!(field_of(&app, 0), "");
}

#[test]
fn escape_right_after_a_pick_gives_up_what_is_spoken() {
    let (mut app, fake) = at_rest("h(t(thread-8*))");
    speak(&mut app, &fake, "Too late.", |app| {
        app.type_text("label:Message", "/effort hi").unwrap();
        app.wait_for("label:Suggestions").unwrap();
        app.press_key("enter").unwrap();
        gone(app, "label:Suggestions");
        app.press_key("escape").unwrap();
        gone(app, "label:Stop listening");
    });
    assert_eq!(field_of(&app, 0), "");
}
