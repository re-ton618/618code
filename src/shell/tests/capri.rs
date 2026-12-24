//! Capri, from her page of Settings and the cell in the bar, with a
//! stand-in for all she hears, thinks and speaks with.

use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_testing::{DragOptions, MemoryStorage};
use serde_json::json;

use super::voice::until_told;
use super::{SOON, count, gone, seconds, start_on};
use crate::storage::SETTINGS_KEY;
use crate::testing::Fake;

#[test]
fn a_talk_from_her_page_shows_in_the_bar_and_stays_to_be_read() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Capri").unwrap();
    app.wait_for("text:/^Opus, as in the default/").unwrap();
    assert_eq!(count(&app, "label:Talk to her"), 0);
    app.press("label:On").unwrap();
    app.wait_for("label:Talk to her").unwrap();
    seconds(&mut app, 1);
    assert!(storage.entries()[SETTINGS_KEY].contains(r#""capri":{"on":true"#));

    app.press("label:Talk to her").unwrap();
    app.wait_for("label:Capri is about to listen").unwrap();
    let start = until_told(&mut app, &fake, "dictation_start");
    let id = start["captureId"].clone();
    fake.says(json!({ "type": "dictation_state", "captureId": id, "state": "recording" }));
    app.wait_for("label:Capri is listening").unwrap();
    // The cell in the bar does what her key does.
    app.press("label:Capri is listening").unwrap();
    until_told(&mut app, &fake, "dictation_stop");
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": "What's up?" }));
    app.wait_for("label:Capri is thinking").unwrap();
    let prompt = until_told(&mut app, &fake, "prompt");
    let asked = prompt["message"].as_str().unwrap();
    assert!(asked.contains("Fix login") && asked.ends_with("What's up?"));

    fake.says(
        json!({ "type": "message_end", "message": { "role": "assistant",
        "content": [{ "type": "text", "text": "All quiet." }] } }),
    );
    fake.says(json!({ "type": "prompt_result", "id": prompt["id"], "status": "completed" }));
    app.wait_for("label:Capri is talking").unwrap();
    assert_eq!(fake.spoken(), ["All quiet."]);
    app.wait_for("text:All quiet.").unwrap();
    fake.has_made(0, 10_000);
    app.wait_until("she is heard", SOON, |_| fake.played().len() == 3)
        .unwrap();
    // After the two cues, as loud as the app's volume has it from the start.
    assert_eq!(fake.played()[2..], [400]);
    fake.has_played(2, None);
    gone(&mut app, "label:Capri is talking");
    assert_eq!(count(&app, "text:What's up?"), 1);
    app.press("label:Start over").unwrap();
    gone(&mut app, "text:All quiet.");
}

#[test]
fn the_apps_volume_is_set_on_her_page_and_kept() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Capri").unwrap();
    app.wait_for("text:618CODE'S VOLUME").unwrap();
    app.wait_for("text:20%").unwrap();
    let right = point(px(100.0), px(0.0));
    app.drag("label:Volume", right, DragOptions::default())
        .unwrap();
    gone(&mut app, "text:20%");
    seconds(&mut app, 1);
    let kept = &storage.entries()[SETTINGS_KEY];
    let kept: serde_json::Value = serde_json::from_str(kept).unwrap();
    // The app's, and not hers.
    let volume = kept["volume"].as_u64().unwrap();
    assert!((21..100).contains(&volume), "{volume}");
    assert!(kept["capri"].get("volume").is_none());

    let mut app = start_on(storage, fake, true);
    app.press("label:Settings").unwrap();
    app.press("label:Capri").unwrap();
    app.wait_for(&format!("text:{volume}%")).unwrap();
}
