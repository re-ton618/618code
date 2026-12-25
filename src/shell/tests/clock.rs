//! The system's clock is set anew while the app runs: what waits waits no
//! longer for that, and times of day are those of the new one.

use std::time::{Duration, UNIX_EPOCH};

use nsh_testing::Headless;
use serde_json::json;

use super::agents::{AUDIO, app, result, send};
use super::voice::{listen, until_told};
use super::{count, gone, seconds};
use crate::format;

/// When the tests' clock begins, in seconds.
pub(super) const BEGAN: u64 = 1_800_000_000;
pub(super) const HOUR: u64 = 3_600;

/// Has the system's clock say that it is this many seconds after that.
pub(super) fn set(app: &mut Headless, seconds: u64) {
    let at = UNIX_EPOCH + Duration::from_secs(seconds);
    app.set_system_time(at).unwrap();
}

#[test]
fn a_clock_set_back_holds_no_message() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Hand it on");
    for status in ["started", "completed"] {
        fake.says(json!({
            "type": "subagent_lifecycle", "payload": { "id": "Reader", "status": status },
        }));
    }
    fake.says(result(&prompt));
    app.wait_for("text:1 subagent").unwrap();
    app.type_text("label:Message", "/permission").unwrap();
    app.press("label:Send").unwrap();
    app.press("text:Accept edits").unwrap();
    gone(&mut app, "text:Accept edits");
    set(&mut app, BEGAN - 2 * HOUR);
    app.type_text("label:Message", "Next").unwrap();
    app.press("label:Send").unwrap();
    let waits = "text:/^Sent once the subagents are done/";
    app.wait_for(waits).unwrap();
    seconds(&mut app, 10);
    assert_eq!(count(&app, waits), 0);
}

#[test]
fn a_clock_set_back_leaves_no_microphone_open() {
    let (mut app, fake) = app(false);
    listen(&mut app, &fake);
    set(&mut app, BEGAN - 2 * HOUR);
    seconds(&mut app, 5 * 60 + 2);
    until_told(&mut app, &fake, "dictation_stop");
}

#[test]
fn a_clock_set_right_tells_the_time_of_day_by_it_and_leaves_the_past() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    fake.says(result(&prompt));
    let ended = |clock: u64| {
        let at = (clock * 1_000) as i64;
        format!("label:/^Turn: .*{}$/", format::moment(at, at))
    };
    app.wait_for(&ended(BEGAN)).unwrap();
    // What was said a day ago or more.
    let past = |app: &Headless| -> Vec<String> {
        let texts = app.screen().texts().into_iter();
        texts
            .filter(|text| text.contains(" Jan, "))
            .map(str::to_owned)
            .collect()
    };
    let before = past(&app);
    assert!(!before.is_empty());

    for clock in [BEGAN + 6 * HOUR, BEGAN - HOUR] {
        // The turn ended some seconds ago.
        set(&mut app, clock + 30);
        seconds(&mut app, 2);
        app.wait_for(&ended(clock)).unwrap();
        assert_eq!(past(&app), before);
    }
}
