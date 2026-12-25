//! The agents that a thread's own hands work to, from the bottom bar to
//! their tabs.

use serde_json::{Value, json};

use super::agents::{AUDIO, app, send};
use super::{Fake, Headless, count, gone, seconds};
use crate::omp::process::Line;

const BAR: &str = "label:Subagents";

pub(super) fn lifecycle(name: &str, status: &str) -> Value {
    json!({ "type": "subagent_lifecycle", "payload": { "id": name, "status": status } })
}

/// The thread at rest was sent something, and its agent handed work to two.
fn handed() -> (Headless, std::sync::Arc<Fake>) {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Hand it on");
    assert_eq!(count(&app, BAR), 0);
    for (name, about) in [
        ("Reader", "Read the decoder"),
        ("Counter", "Count the lines"),
    ] {
        fake.says(lifecycle(name, "started"));
        fake.says(json!({ "type": "subagent_progress", "payload": {
            "assignment": "Look at all of it.",
            "progress": { "id": name, "description": about },
        } }));
    }
    app.wait_for("text:2 subagents").unwrap();
    (app, fake)
}

/// Opens the one of this name from the bar. It did nothing yet.
fn open(app: &mut Headless, fake: &Fake, name: &str) {
    app.press(BAR).unwrap();
    app.press(&format!("label:{name}")).unwrap();
    app.wait_for(&format!("role:tab >> text:{name}")).unwrap();
    seconds(app, 1);
    fake.told();
    fake.says(json!({
        "type": "response", "id": format!("subagent-past {name}"), "success": true,
        "data": { "entries": [] },
    }));
    app.wait_for("text:Nothing said yet.").unwrap();
}

#[test]
fn one_opens_from_the_bar_and_says_what_it_does_as_it_does_it() {
    let (mut app, fake) = handed();
    app.wait_for("text:2 running").unwrap();
    open(&mut app, &fake, "Reader");
    app.wait_for("text:Read the decoder").unwrap();
    app.press("label:Task").unwrap();
    app.wait_for("text:Look at all of it.").unwrap();
    // The bar goes on about the thread, and nothing but the message is there
    // to be set.
    app.wait_for(&format!("label:Switch thread >> text:{AUDIO}"))
        .unwrap();
    assert_eq!(count(&app, "label:Model"), 0);
    assert_eq!(count(&app, "label:Attach files"), 0);

    let event = |name: &str, text: &str| {
        json!({ "type": "subagent_event", "payload": { "id": name, "event": {
            "type": "message_update",
            "message": { "role": "assistant", "content": [{ "type": "text", "text": text }] },
        } } })
    };
    fake.says(event("Counter", "Not here"));
    fake.says(event("Reader", "It fills"));
    app.wait_for("text:It fills").unwrap();
    fake.says(event("Reader", "It fills a ring"));
    app.wait_for("text:It fills a ring").unwrap();
    assert!(!app.shows("Not here"));

    fake.says(lifecycle("Reader", "completed"));
    app.wait_for("text:Finished. It takes no more messages.")
        .unwrap();
    assert_eq!(count(&app, "label:Message"), 0);
    app.wait_for("text:1 running").unwrap();
    app.press(&format!("label:Show {AUDIO} >> nth=0")).unwrap();
    app.wait_for("label:Working").unwrap();
}

#[test]
fn one_is_told_something_and_stopped_and_its_thread_goes_on() {
    let (mut app, fake) = handed();
    open(&mut app, &fake, "Counter");
    app.type_text("label:Message", "Only the files of ours")
        .unwrap();
    app.press("label:Send").unwrap();
    seconds(&mut app, 1);
    let id = told(&fake, "Only the files of ours");
    assert_eq!(app.screen().input_text("label:Message").unwrap(), Some(""));
    fake.says(json!({ "type": "response", "id": id, "success": true }));
    gone(&mut app, "text:Nothing said yet.");

    app.press("label:Stop this subagent").unwrap();
    app.wait_for("text:Stopped. It takes no more messages.")
        .unwrap();
    gone(&mut app, "label:Stop this subagent");
    let cancel = Line::Json(json!({ "type": "cancel_subagent", "subagentId": "Counter" }));
    assert!(fake.told().contains(&cancel));
    app.wait_for("text:1 running").unwrap();
    app.press(&format!("role:tab >> text:{AUDIO}")).unwrap();
    app.wait_for("label:Working").unwrap();
}

/// The id of the message that was sent to one.
fn told(fake: &Fake, text: &str) -> Value {
    let told = fake.told();
    let [Line::Json(sent)] = &told[..] else {
        panic!("a message goes out, not {told:?}");
    };
    assert_eq!(sent["type"], "steer_subagent");
    assert_eq!(sent["message"], text);
    sent["id"].clone()
}

#[test]
fn a_message_that_is_refused_is_back_with_why_and_still_there_as_it_ends() {
    let (mut app, fake) = handed();
    open(&mut app, &fake, "Counter");
    app.type_text("label:Message", "Faster").unwrap();
    app.submit("label:Message").unwrap();
    seconds(&mut app, 1);
    let id = told(&fake, "Faster");
    let why = "The limit is reached.";
    fake.says(json!({ "type": "response", "id": id, "success": false, "error": why }));
    app.wait_for("text:Not sent. The limit is reached.")
        .unwrap();
    seconds(&mut app, 1);
    assert!(app.shows("Not sent. The limit is reached."));
    let typed = app.screen().input_text("label:Message").unwrap();
    assert_eq!(typed, Some("Faster"));
    app.type_text("label:Message", ", please").unwrap();
    gone(&mut app, "text:Not sent. The limit is reached.");

    fake.says(lifecycle("Counter", "completed"));
    app.wait_for("text:Finished. It takes no more messages.")
        .unwrap();
    app.wait_for("text:Faster, please").unwrap();
}

#[test]
fn archiving_the_thread_closes_the_tabs_of_those_it_handed_work_to() {
    let (mut app, fake) = handed();
    open(&mut app, &fake, "Reader");
    app.right_click(&format!("label:{AUDIO} >> nth=0")).unwrap();
    app.press("text:Archive").unwrap();
    gone(&mut app, "role:tab >> text:Reader");
    gone(&mut app, &format!("role:tab >> text:{AUDIO}"));
    gone(&mut app, BAR);
    assert!(fake.ended(0));
}
