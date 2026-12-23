//! Speaking a message, from the press to the words in the field, with a
//! stand-in for what hears it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_testing::Headless;
use serde_json::{Value, json};

use super::agents::{FRAME, app, drawn};
use super::{bounds, count, gone, seconds};
use crate::omp::process::Line;
use crate::testing::Fake;

/// Until the last process is told `kind`: all of that.
fn until_told(app: &mut Headless, fake: &Fake, kind: &str) -> Value {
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
fn listen(app: &mut Headless, fake: &Fake) -> String {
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
