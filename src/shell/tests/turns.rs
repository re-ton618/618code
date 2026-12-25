//! Turns that end: their work folds, their figures are told, and the list
//! stays where the user has it.

use nsh_core::prelude::*;
use nsh_testing::Headless;
use serde_json::{Value, json};

use super::agents::{AUDIO, app, chunk, result, send};
use super::chat::open;
use super::{bounds, count, gone, seconds};
use crate::testing::Fake;

const WORKED: &str = "label:/^Worked for/";

/// It runs a command and says what that takes of the model.
fn runs(fake: &Fake, call: &str, command: &str) {
    fake.says(json!({
        "type": "tool_execution_start", "toolCallId": call, "toolName": "bash",
        "args": { "command": command },
    }));
    fake.says(json!({
        "type": "tool_execution_end", "toolCallId": call, "toolName": "bash", "isError": false,
        "result": { "content": [{ "type": "text", "text": "ok" }] },
    }));
}

fn request(input: u64, cached: u64, output: u64) -> Value {
    json!({ "type": "message_end", "message": { "role": "assistant", "usage": {
        "input": input, "output": output, "cacheRead": cached, "cacheWrite": 0,
        "totalTokens": input + output + cached, "cost": { "total": 0.04 },
    } } })
}

fn last(app: &Headless, selector: &str) -> String {
    format!("{selector} >> nth={}", count(app, selector) - 1)
}

fn top(app: &Headless, selector: &str) -> Points {
    bounds(app, selector).origin.y
}

#[test]
fn a_turn_folds_as_it_ends_and_unfolds_where_it_is() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Build it");
    let before = count(&app, WORKED);
    for call in 0..30 {
        runs(&fake, &format!("c{call}"), &format!("make {call}"));
    }
    fake.says(request(1_000, 9_000, 100));
    fake.says(chunk("It is **built**."));
    fake.says(request(500, 9_500, 50));
    app.wait_for("label:Ran make 29").unwrap();
    app.wait_for("text:/It is/").unwrap();
    assert_eq!(count(&app, WORKED), before, "it runs, and hides nothing");

    fake.says(result(&prompt));
    gone(&mut app, "label:Ran make 29");
    seconds(&mut app, 1);
    assert!(!app.shows("Jump to latest"), "it is at its end still");
    app.wait_for("text:30 steps").unwrap();
    app.wait_for("label:/^Turn: \\d\\d:\\d\\d, 20k in, 150 out, \\$0.08, 92% cached$/")
        .unwrap();
    app.press("label:Copy answer >> nth=1").unwrap();
    assert_eq!(app.screen().clipboard(), Some("It is **built**."));
    app.wait_for("text:Copied").unwrap();

    let row = last(&app, WORKED);
    let at = top(&app, &row);
    app.press(&row).unwrap();
    app.wait_for("label:Ran make 0").unwrap();
    seconds(&mut app, 1);
    assert_eq!(top(&app, &last(&app, WORKED)), at);
    assert!(app.shows("Jump to latest"));
    app.press(&last(&app, WORKED)).unwrap();
    gone(&mut app, "label:Ran make 0");
    gone(&mut app, "text:Jump to latest");
}

#[test]
fn a_turn_that_fits_its_tab_unfolds_and_is_at_its_end_still() {
    let (mut app, _) = app(false);
    app.press(&format!("label:{AUDIO}")).unwrap();
    app.wait_for(WORKED).unwrap();
    let row = last(&app, WORKED);
    app.press(&row).unwrap();
    app.wait_for("label:Edited src/axis/time.rs").unwrap();
    seconds(&mut app, 1);
    assert!(!app.shows("Jump to latest"));
}

#[test]
fn what_the_user_scrolled_up_to_stays_as_a_turn_ends_and_the_tab_is_left() {
    let (mut app, fake) = app(false);
    let title = "Flaky checkout test";
    let prompt = send(&mut app, &fake, title, "Once more");
    for call in 0..10 {
        runs(&fake, &format!("c{call}"), &format!("make {call}"));
    }
    app.wait_for("label:Ran make 9").unwrap();
    app.scroll("label:Ran make 9", px(-900.0)).unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    seconds(&mut app, 1);
    let places = |app: &Headless| -> Vec<Points> {
        let rows = 0..count(app, WORKED);
        rows.map(|at| top(app, &format!("{WORKED} >> nth={at}")))
            .filter(|top| (100.0..700.0).contains(&top.0))
            .collect()
    };
    let before = places(&app);
    assert!(before.len() > 3, "{before:?}");
    fake.says(chunk("Done."));
    fake.says(result(&prompt));
    seconds(&mut app, 1);
    assert_eq!(places(&app), before);

    app.press(&format!("label:{AUDIO}")).unwrap();
    app.wait_for(&format!("role:tab >> text:{AUDIO}")).unwrap();
    app.press(&format!("role:tab >> text:{title}")).unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    seconds(&mut app, 1);
    assert_eq!(places(&app), before);
}

#[test]
fn what_came_of_a_turn_that_failed_is_never_folded() {
    let mut app = open(&[7]);
    app.wait_for("label:Retry").unwrap();
    app.wait_for("text:/The provider is overloaded/").unwrap();
    // Nothing is known of it but when it ended.
    app.wait_for("label:/^Turn: .*\\d\\d:\\d\\d$/").unwrap();
    assert_eq!(count(&app, "label:Read src/auth/callback.ts"), 0);
}
