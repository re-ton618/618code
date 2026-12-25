//! What is new in the threads, from what their agents say to the sound of
//! it, and its page of Settings.

use std::sync::Arc;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

use super::agents::{AUDIO, app, chunk, result, send};
use super::{SOON, count, gone, seconds, start_on};
use crate::model::news::Kind;
use crate::omp::sound;
use crate::storage::{SETTINGS_KEY, WORK_KEY};
use crate::testing::Fake;

#[test]
fn a_thread_that_finishes_is_heard_as_loud_as_the_app_is() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    fake.says(chunk("Done."));
    fake.says(result(&prompt));
    app.wait_until("it sounds", SOON, |_| fake.plays() == 1)
        .unwrap();
    assert_eq!(
        fake.played(),
        [sound::peak(&sound::news(Kind::Finished, 20))]
    );
    fake.has_played(0, None);
    seconds(&mut app, 60);
    assert_eq!(fake.played().len(), 1);
}

#[test]
fn its_page_turns_each_kind_off_and_says_where_nothing_is_shown() {
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), Arc::default(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Notifications").unwrap();
    app.wait_for("text:/^Your system shows no notifications/")
        .unwrap();
    assert_eq!(count(&app, "label:Off"), 5);
    for off in 0..5 {
        app.press(&format!("label:Off >> nth={off}")).unwrap();
    }
    seconds(&mut app, 1);
    let kept: serde_json::Value = serde_json::from_str(&storage.entries()[SETTINGS_KEY]).unwrap();
    let off = json!({
        "needs_you": false, "failed": false, "finished": false,
        "needs_you_sound": false, "finished_sound": false,
    });
    assert_eq!(kept["alerts"], off);
}

#[test]
fn a_thread_is_muted_from_its_menu_and_marked_until_it_is_not() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    let choose = |app: &mut Headless, item: &str| {
        app.right_click(&format!("label:{AUDIO}")).unwrap();
        app.press(&format!("text:{item}")).unwrap();
    };
    choose(&mut app, "Mute");
    app.wait_for("label:Muted").unwrap();
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    fake.says(result(&prompt));
    seconds(&mut app, 5);
    assert!(fake.played().is_empty());
    assert!(storage.entries()[WORK_KEY].contains(r#""muted":true"#));
    choose(&mut app, "Unmute");
    gone(&mut app, "label:Muted");
}
