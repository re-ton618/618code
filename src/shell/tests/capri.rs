//! Capri, from her tab, her page of Settings and the cell in the bar, with a
//! stand-in for all she hears, thinks and speaks with.

use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_testing::{DragOptions, Headless, MemoryStorage};
use serde_json::{Value, json};

use super::voice::until_told;
use super::{SOON, count, gone, seconds, start_on};
use crate::storage::{SETTINGS_KEY, TALK_KEY};
use crate::testing::Fake;

/// The app with her turned on and her tab open.
fn her_tab(fake: &Arc<Fake>) -> (Headless, Arc<MemoryStorage>) {
    let on = r#"{"volume":20,"capri":{"on":true}}"#;
    let storage = MemoryStorage::new([(SETTINGS_KEY.to_owned(), on.to_owned())]);
    let mut app = start_on(storage.clone(), fake.clone(), false);
    open(&mut app);
    (app, storage)
}

fn open(app: &mut Headless) {
    app.press("label:File").unwrap();
    app.press("text:Capri").unwrap();
    app.wait_for("role:tab >> text:Capri").unwrap();
    app.wait_for("label:Talk to her").unwrap();
}

/// Asks her `what`, from the cell in her tab; the id of the prompt.
fn ask(app: &mut Headless, fake: &Fake, what: &str) -> Value {
    let prompt = say(app, fake, what);
    let asked = prompt["message"].as_str().unwrap();
    assert!(asked.contains("Fix login") && asked.ends_with(what));
    prompt["id"].clone()
}

/// The same; what her model is given.
fn say(app: &mut Headless, fake: &Fake, what: &str) -> Value {
    app.press("label:Talk to her").unwrap();
    app.wait_for("label:Capri is about to listen").unwrap();
    let start = until_told(app, fake, "dictation_start");
    let id = start["captureId"].clone();
    fake.says(json!({ "type": "dictation_state", "captureId": id, "state": "recording" }));
    app.wait_for("label:Capri is listening").unwrap();
    // The cell in the bar does what her key does.
    app.press("label:Capri is listening").unwrap();
    until_told(app, fake, "dictation_stop");
    fake.says(json!({ "type": "dictation_end", "captureId": id, "text": what }));
    app.wait_for("label:Capri is thinking").unwrap();
    until_told(app, fake, "prompt")
}

fn answers(fake: &Fake, id: &Value, says: &str) {
    fake.says(
        json!({ "type": "message_end", "message": { "role": "assistant",
        "content": [{ "type": "text", "text": says }] } }),
    );
    fake.says(json!({ "type": "prompt_result", "id": id, "status": "completed" }));
}

#[test]
fn a_talk_is_had_and_read_in_her_tab_and_forgotten_on_a_second_press() {
    let fake = Arc::<Fake>::default();
    let (mut app, storage) = her_tab(&fake);
    app.wait_for("text:/^Nothing was said yet/").unwrap();
    assert_eq!(count(&app, "label:Forget all"), 0);
    let id = ask(&mut app, &fake, "What's up?");
    // What was heard shows before it is answered.
    app.wait_for("text:What's up?").unwrap();
    app.wait_for("label:Thinking. Press to stop").unwrap();
    answers(&fake, &id, "All quiet.");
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

    app.hover("label:Forget all").unwrap();
    app.press("label:Forget all").unwrap();
    app.wait_for("text:Forget all?").unwrap();
    app.hover("label:Talk to her").unwrap();
    app.wait_for("text:Forget all").unwrap();
    assert_eq!(count(&app, "text:All quiet."), 1);
    app.press("label:Forget all").unwrap();
    app.press("label:Forget all").unwrap();
    gone(&mut app, "text:All quiet.");
    seconds(&mut app, 1);
    assert!(!storage.entries()[TALK_KEY].contains("quiet"));
}

/// Her tab as she says what she is about to pass on.
fn telling() -> (Headless, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    let (mut app, _) = her_tab(&fake);
    let form = say(&mut app, &fake, "Tell the chart one to commit.");
    let asked = form["message"].as_str().unwrap();
    let line = asked.lines().find(|line| line.contains("\"Chart axis\""));
    let number = line.and_then(|line| line.split('.').next()).unwrap();
    answers(&fake, &form["id"], &format!("{number} | Commit."));
    app.wait_for("label:/^Capri is about to send/").unwrap();
    assert_eq!(fake.spoken(), ["Telling Chart axis in lattice: Commit."]);
    app.wait_for("text:Telling").unwrap();
    (app, fake)
}

#[test]
fn a_message_she_passes_on_is_stopped_from_her_tab_or_seen_there_and_in_the_thread() {
    let (mut app, fake) = telling();
    app.press("label:About to send it. Press to stop it")
        .unwrap();
    app.wait_for("text:You stopped it").unwrap();
    app.wait_for("text:Not told").unwrap();
    seconds(&mut app, 2);
    let processes = fake.started();

    let (mut app, fake) = telling();
    fake.has_made(0, 10_000);
    app.wait_until("she is heard", SOON, |_| fake.played().len() == 3)
        .unwrap();
    assert_eq!(fake.started(), processes);
    fake.has_played(2, None);
    app.wait_for("text:Sent").unwrap();
    // The thread's agent is started with it.
    app.wait_until("it goes", SOON, |_| fake.started() > processes)
        .unwrap();
    app.press("label:Chart axis").unwrap();
    app.wait_for("text:Through Capri").unwrap();
}

#[test]
fn an_answer_that_comes_while_her_tab_is_closed_is_there_and_kept() {
    let fake = Arc::<Fake>::default();
    let (mut app, storage) = her_tab(&fake);
    let id = ask(&mut app, &fake, "What's up?");
    app.press_key("ctrl+shift+w").unwrap();
    gone(&mut app, "role:tab >> text:Capri");
    answers(&fake, &id, "All quiet.");
    app.wait_for("label:Capri is talking").unwrap();
    app.press("label:Capri is talking").unwrap();
    open(&mut app);
    app.wait_for("text:All quiet.").unwrap();

    // Closed at once: what waits to be saved still is.
    app.quit_request().unwrap();
    app.press("label:Quit").unwrap();
    assert!(app.quit());
    let mut app = start_on(storage, Arc::default(), false);
    app.wait_for("text:What's up?").unwrap();
    app.wait_for("text:All quiet.").unwrap();
}

#[test]
fn a_question_that_gets_no_answer_says_why_under_it() {
    let fake = Arc::<Fake>::default();
    let (mut app, storage) = her_tab(&fake);
    let id = ask(&mut app, &fake, "What's up?");
    fake.says(
        json!({ "type": "prompt_result", "id": id, "agentInvoked": true, "status": "error",
            "error": { "message": "Overloaded", "retryable": true }, "sessionSettled": true }),
    );
    app.wait_for("text:Overloaded").unwrap();
    app.wait_for("label:Capri is talking").unwrap();
    assert!(fake.spoken()[0].starts_with("I can't get my head straight"));
    seconds(&mut app, 1);
    let mut app = start_on(storage, Arc::default(), false);
    app.wait_for("text:What's up?").unwrap();
    app.wait_for("text:Overloaded").unwrap();
}

#[test]
fn her_page_turns_her_on_and_leads_to_her_tab() {
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), Arc::default(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Capri").unwrap();
    app.wait_for("text:/^Opus, as in the default/").unwrap();
    app.press("label:Open her tab").unwrap();
    app.press("label:/^Capri is off/").unwrap();
    app.press("label:On >> nth=0").unwrap();
    seconds(&mut app, 1);
    let kept = |of: &str| storage.entries()[SETTINGS_KEY].contains(of);
    // She speaks up by herself only where that is asked for too.
    assert!(kept(r#""capri":{"on":true,"model":"","tells":false}"#));
    app.press("label:On >> nth=1").unwrap();
    seconds(&mut app, 1);
    assert!(kept(r#""tells":true"#));
    app.press("label:Open her tab").unwrap();
    app.wait_for("label:Talk to her").unwrap();
}

#[test]
fn the_apps_volume_is_set_for_all_that_sounds_and_her_page_leads_there() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Capri").unwrap();
    app.press("label:Set it for the whole app").unwrap();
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
    app.press("label:Notifications").unwrap();
    app.wait_for(&format!("text:{volume}%")).unwrap();
}
