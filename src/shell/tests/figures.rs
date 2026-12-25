//! What a turn took: the figures under an answer as Settings has them.

use std::sync::Arc;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{AUDIO, chunk, result, send};
use super::{seconds, start_on};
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
