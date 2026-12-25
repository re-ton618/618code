//! What a turn and a thread took: the figures under an answer as Settings has
//! them, and what fills the model's context.

use std::sync::Arc;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{AUDIO, app, chunk, result, send};
use super::{gone, seconds, start_on};
use crate::storage::SETTINGS_KEY;
use crate::testing::Fake;

fn answered(output: u64, took: f64, first: f64) -> Value {
    json!({ "type": "message_end", "message": { "role": "assistant", "usage": {
        "input": 1_000, "output": output, "cacheRead": 9_000, "cacheWrite": 0,
        "totalTokens": 10_000 + output, "cost": { "total": 0.04 },
    }, "duration": took, "ttft": first } })
}

/// Has a turn of two requests in the thread called [`AUDIO`].
fn turn(app: &mut Headless, fake: &Fake) {
    let prompt = send(app, fake, AUDIO, "Go on");
    fake.says(answered(100, 1_000.9, 600.0));
    fake.says(chunk("Done."));
    fake.says(answered(600, 2_000.0, 900.0));
    fake.says(result(&prompt));
}

fn turned(app: &mut Headless, figure: usize, says: &str) {
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    // After those of the two sidebars.
    app.press(&format!("label:{says} >> nth={}", figure + 2))
        .unwrap();
    app.press(&format!("role:tab >> text:{AUDIO}")).unwrap();
}

#[test]
fn an_answer_has_the_figures_that_settings_shows_and_so_it_stays() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::new(Fake::default());
    let mut app = start_on(storage.clone(), fake.clone(), false);
    turn(&mut app, &fake);
    let all = "20k in, 700 out, \\$0.08, 200 tokens/s, 90% cached$/";
    app.wait_for(&format!("label:/^Turn: .*\\d\\d:\\d\\d, {all}"))
        .unwrap();
    turned(&mut app, 4, "Shown");
    app.wait_for("label:/200 tokens.s, 0.8s to first token, 90% cached$/")
        .unwrap();
    for figure in 0..2 {
        turned(&mut app, figure, "Hidden");
    }
    app.wait_for("label:/^Turn: .*s, \\$0.08, 200 tokens.s, 0.8s to first token$/")
        .unwrap();
    seconds(&mut app, 1);
    let kept = storage.entries()[SETTINGS_KEY].clone();
    let figures =
        r#""figures":{"time":false,"tokens":false,"cost":true,"speed":true,"first":true}"#;
    assert!(kept.contains(figures), "{kept}");
}

#[test]
fn a_press_on_the_context_asks_what_fills_it_each_time_it_opens() {
    let (mut app, fake) = app(false);
    turn(&mut app, &fake);
    app.wait_for("text:5% context").unwrap();
    fake.told();
    app.press("label:Context").unwrap();
    app.wait_for("text:/^Asking OMP/").unwrap();
    let asked = |fake: &Fake| {
        let told = format!("{:?}", fake.told());
        told.matches("/context").count()
    };
    assert_eq!(asked(&fake), 1);
    fake.says(json!({ "type": "command_output", "text": "\
        Context window: 200000 tokens (7% used)\n  \
          System prompt    [░░] 3%  6000 tokens\n  \
          System tools     [░░] 4%  8000 tokens\n  \
          Auto-compact buf [█░] 15%  30000 tokens\n  \
          Free             [█░] 78%  156000 tokens" }));
    for row in [
        "Used: 14,000 tokens, 7.0%",
        "System prompt: 6,000 tokens, 3.0%",
        "Tools: 8,000 tokens, 4.0%",
        "Free: 156,000 tokens, 78%",
        "Kept free: 30,000 tokens, 15%",
    ] {
        app.wait_for(&format!("label:{row}")).unwrap();
    }
    // The last request took 10,600, and that is what the bar tells.
    app.wait_for("text:/^The bar says 5%, by what the last request/")
        .unwrap();
    app.press("label:Context").unwrap();
    gone(&mut app, "text:Kept free");
    app.press("label:Context").unwrap();
    app.wait_for("text:/^Asking OMP/").unwrap();
    assert_eq!(asked(&fake), 1);
}

#[test]
fn a_turn_without_figures_is_still_called_one() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    for kind in ["start", "end"] {
        fake.says(json!({
            "type": format!("tool_execution_{kind}"), "toolCallId": "c", "toolName": "bash",
            "args": { "command": "make" }, "result": { "content": [] }, "isError": false,
        }));
    }
    fake.says(chunk("Done."));
    fake.says(result(&prompt));
    for figure in 0..4 {
        turned(&mut app, figure, "Hidden");
    }
    app.wait_for("label:/^Turn$/").unwrap();
    assert!(!app.shows("label:/^Turn: $/"));
}
