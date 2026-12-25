//! The app as it is laid out on a phone, headless.

use std::sync::Arc;

use nsh_core::ViewKind;
use nsh_core::picker::PickedFile;
use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::phone_frame::there;
use super::{EngineConfig, config_of, count};
use crate::agent::Agent;
use crate::model::catalog::Asked;
use crate::model::{Model, ThreadId};
use crate::remote::link::phone::Event;
use crate::remote::wire::{Said, ToPhone};
use crate::storage::LAYOUT_KEY;
use crate::testing::{self, Fake, document};

/// As large as a Galaxy S Ultra, in points.
const SCREEN: Size<Points> = Size {
    width: px(412.0),
    height: px(915.0),
};

fn layout(tab: &str) -> String {
    format!(r#"{{"windows":[{{"id":0,"layout":"h(t({tab}*))","focus":"{tab}"}}]}}"#)
}

/// The app on the test world with the `tab` in front (`thread-1`, `agents`),
/// `fake` in OMP's place and `change` made to the model it begins with.
pub(super) fn phone(tab: &str, fake: Arc<Fake>, change: fn(&mut Model)) -> Headless {
    Headless::start(config(tab, fake, change)).unwrap()
}

fn config(tab: &str, fake: Arc<Fake>, change: fn(&mut Model)) -> EngineConfig {
    let storage = MemoryStorage::new([(LAYOUT_KEY.to_owned(), layout(tab))]);
    let mut config = config_of(testing::phone_root(fake, false, change), storage, None);
    config.viewport = SCREEN;
    config
}

/// The threads of the test world, by their tabs.
const RUNS: &str = "thread-1";
const ASKS_TO_RUN: &str = "thread-2";
const ASKS_WHICH: &str = "thread-4";
const RESTS: &str = "thread-10";

/// The page of a thread of the test world.
fn thread(tab: &str) -> Headless {
    let mut app = phone(tab, Arc::default(), |_| {});
    app.wait_for("label:Message").unwrap();
    app
}

fn typed(app: &Headless) -> String {
    let typed = app.screen().input_text("label:Message").unwrap();
    typed.unwrap_or_default().to_owned()
}

#[test]
fn enter_is_a_new_line_and_the_cell_sends() {
    let mut app = thread(RESTS);
    app.type_text("label:Message", "Tidy up").unwrap();
    app.press_key("enter").unwrap();
    app.type_text("label:Message", "the logs").unwrap();
    assert_eq!(typed(&app), "Tidy up\nthe logs");
    assert_eq!(count(&app, "label:Stop"), 0);

    app.press("label:Send").unwrap();
    app.wait_for("text:Tidy up\nthe logs").unwrap();
    assert_eq!(typed(&app), "");
    // The box has one while nothing is typed.
    app.wait_for("label:Stop").unwrap();
}

#[test]
fn a_turn_is_stopped_from_the_box_and_while_something_is_typed_from_the_menu() {
    let mut app = thread(RUNS);
    app.press("label:Stop").unwrap();
    app.wait_for("text:Stopped").unwrap();
    app.wait_for_gone("label:Stop", super::SOON).unwrap();

    let mut app = thread(RUNS);
    app.type_text("label:Message", "Then the docs").unwrap();
    app.press("label:What to do with it").unwrap();
    app.press("label:Stop").unwrap();
    app.wait_for("text:Stopped").unwrap();
}

#[test]
fn a_message_to_a_thread_that_works_goes_the_other_way_by_a_long_press() {
    let mut app = thread(RUNS);
    app.type_text("label:Message", "Then the docs").unwrap();
    app.long_press("label:Steer").unwrap();
    app.wait_for("text:NEXT").unwrap();
    app.wait_for("text:Then the docs").unwrap();
    app.press("label:Remove").unwrap();
    app.wait_for_gone("text:Then the docs", super::SOON)
        .unwrap();
}

#[test]
fn the_bar_leads_through_all_that_wait_without_the_list() {
    let mut app = thread(RUNS);
    let next = "label:Show the next thread that needs you";
    app.wait_for(&format!("{next} >> text:2")).unwrap();
    app.press(next).unwrap();
    app.wait_for("text:/^Needs an answer/").unwrap();
    app.wait_for(&format!("{next} >> text:1")).unwrap();
    app.press(next).unwrap();
    app.press("label:Allow once").unwrap();
    // The one that wants an answer still does.
    app.wait_for(&format!("{next} >> text:1")).unwrap();
    // The pages that were gone through are not in the way back.
    app.press("label:Back").unwrap();
    app.wait_for("label:Search threads").unwrap();
}

#[test]
fn an_approval_waits_over_the_box_and_is_given_there() {
    for (press, row) in [
        ("label:Allow once", "label:/^Allowed cargo test/"),
        ("label:Always", "label:/^Allowed cargo test/"),
        ("label:Deny", "label:/^Denied cargo test/"),
    ] {
        let mut app = thread(ASKS_TO_RUN);
        app.wait_for("text:Wants to run a command").unwrap();
        // The conversation tells of it too.
        app.wait_for("label:/^Asks cargo test/").unwrap();
        app.press(press).unwrap();
        app.wait_for(row).unwrap();
        app.wait_for_gone("text:Wants to run a command", super::SOON)
            .unwrap();
    }
}

#[test]
fn a_question_is_answered_by_a_row_or_in_words() {
    let mut app = thread(ASKS_WHICH);
    app.press("label:Error at once").unwrap();
    app.wait_for("label:Answered Error at once").unwrap();
    app.wait_for_gone("label:Wait up to a second", super::SOON)
        .unwrap();

    let mut app = thread(ASKS_WHICH);
    app.type_text("label:Message", "Neither, drop it").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Answered Neither, drop it").unwrap();
}

#[test]
fn a_finger_that_scrolls_up_stays_there_as_more_is_said() {
    // One with a long past.
    let mut app = thread("thread-8");
    app.wait_for("label:Message").unwrap();
    assert_eq!(count(&app, "label:Jump to latest"), 0);
    let list = "text:Flaky checkout test >> nth=1";
    app.scroll(list, px(-600.0)).unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    super::seconds(&mut app, 2);
    assert_eq!(count(&app, "label:Jump to latest"), 1);
    app.press("label:Jump to latest").unwrap();
    app.wait_for_gone("label:Jump to latest", super::SOON)
        .unwrap();
}

fn keyboard(app: &mut Headless, height: f32) {
    app.set_environment("the keyboard", |environment| {
        environment.keyboard_height = px(height);
    })
    .unwrap();
}

#[test]
fn nothing_leads_to_the_latest_once_the_keyboard_went_and_all_of_it_shows() {
    let mut app = thread(ASKS_TO_RUN);
    keyboard(&mut app, 420.0);
    app.scroll("text:Gapless playback of Opus >> nth=1", px(-2000.0))
        .unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    super::seconds(&mut app, 1);
    keyboard(&mut app, 0.0);
    app.wait_for_gone("label:Jump to latest", super::SOON)
        .unwrap();
}

#[test]
fn what_is_picked_goes_with_the_message_and_can_be_taken_off() {
    let cache = testing::Folder::new("picked", &[("there", "")]);
    let mut config = config(RESTS, Arc::default(), |_| {});
    config.cache.location = nsh_engine::CacheLocation::Dir(cache.to_path_buf());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:Message").unwrap();
    app.on_pick(|_| {
        ["door.png", "../../key.png"]
            .map(|name| PickedFile::new(name, "image/png", vec![1, 2, 3].into()))
            .into()
    });
    app.press("label:Attach").unwrap();
    app.press("label:Pictures").unwrap();
    app.wait_for("text:door.png").unwrap();
    app.wait_for("text:key.png").unwrap();
    app.press("label:Remove file >> nth=1").unwrap();
    app.wait_for_gone("text:key.png", super::SOON).unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Stop").unwrap();
    app.wait_for("text:door.png").unwrap();
    assert_eq!(count(&app, "label:Remove file"), 0);
}

#[test]
fn a_picture_that_only_the_computer_has_shows_as_a_file() {
    let mut app = phone(RESTS, Arc::default(), |model| {
        let thread = model.threads.get_mut(&ThreadId(10)).unwrap();
        let file = "/there/from-phones/e6-door.png".into();
        thread.desk.draft.files.push(file);
    });
    app.wait_for("text:door.png").unwrap();
    let draws = |app: &Headless| {
        let nodes = app.screen().layout_nodes();
        nodes.iter().any(|of| of.kind == ViewKind::Image)
    };
    assert!(draws(&app));
    app.fail_images("*door.png").unwrap();
    assert!(!draws(&app));
    app.wait_for("text:door.png").unwrap();
}

#[test]
fn a_command_opens_the_list_of_what_it_is_for() {
    for (command, choice) in [
        ("/model", "label:Gemini Flash"),
        ("/effort", "label:High"),
        ("/permission", "label:Accept edits"),
    ] {
        let mut app = thread(RESTS);
        app.type_text("label:Message", command).unwrap();
        app.press("label:Send").unwrap();
        app.wait_for(choice).unwrap();
        // It opens once.
        app.back().unwrap();
        app.wait_for_gone(choice, super::SOON).unwrap();
        assert_eq!(typed(&app), "");
    }
}

#[test]
fn the_models_show_as_the_computer_tells_them() {
    let fake = Arc::<Fake>::default();
    let mut app = phone(RESTS, fake.clone(), |model| {
        there(model);
        model.offers.of_mut(Agent::Omp).asked = Asked::Waiting;
    });
    app.wait_for("label:Message").unwrap();
    app.press("label:Model").unwrap();
    app.press("label:/^Model: /").unwrap();
    app.wait_for("text:Asking OMP for its models\u{2026}")
        .unwrap();
    let one = json!({ "selector": "a/one", "name": "Acme One", "provider": "Acme",
        "context": 1000, "efforts": ["low"] });
    let told = document("models/omp", json!({ "told": true, "models": [one] }));
    fake.computer_tells(Event::Told(told));
    app.wait_for("label:Acme One").unwrap();
    let many = (1..10).map(|of| {
        json!({ "selector": format!("a/{of}"), "name": format!("Acme {of}"),
            "provider": "Acme", "context": 1000, "efforts": ["low"] })
    });
    let told = document(
        "models/omp",
        json!({ "told": true, "models": many.collect::<Vec<_>>() }),
    );
    fake.computer_tells(Event::Told(told));
    app.press("label:Close").unwrap();
    app.wait_for_gone("label:Acme One", super::SOON).unwrap();
    app.press("label:Model").unwrap();
    app.press("label:/^Model: /").unwrap();
    app.type_text("label:Search models", "nobody's").unwrap();
    app.wait_for("text:No models found.").unwrap();
}

/// All that was said in the first thread.
fn said(changes: u64, kinds: &[Value]) -> ToPhone {
    let entry = |kind| serde_json::from_value(json!({ "at": 1_799_999_000_000_i64, "kind": kind }));
    let entries = (0..).zip(kinds.iter().map(|kind| entry(kind).unwrap()));
    ToPhone::Said(Said {
        thread: 1,
        length: kinds.len() as u32,
        changes,
        anew: true,
        entries: entries.collect(),
        ..Said::default()
    })
}

#[test]
fn a_row_is_made_anew_where_the_computer_tells_something_else_in_its_place() {
    let fake = Arc::<Fake>::default();
    let mut app = phone(RUNS, fake.clone(), there);
    app.wait_for("label:Message").unwrap();
    let setup = json!({ "profile": 3, "agent": "omp", "model": "a/opus", "effort": "medium",
        "permission": "ask" });
    let user = |text: &str| json!({ "user": { "text": text } });
    let agent = |text: &str| json!({ "assistant": { "text": text, "streaming": false } });
    let end = json!({ "turn_end": { "outcome": "finished", "took": 5, "spent": {} } });
    fake.computer_tells(Event::Came);
    for told in [
        ToPhone::Hello {
            app: "0.1.0".into(),
            name: "tower".into(),
            speaks: 1,
            run: 7,
            clock: None,
        },
        document("project/0", json!({ "folder": "/nowhere/harbor" })),
        document(
            "thread/1",
            json!({ "project": 0, "title": "Fix login", "setup": setup, "status": "idle",
                "begun": true }),
        ),
        ToPhone::Whole,
        said(3, &[user("Fix it."), agent("It is mended."), end.clone()]),
    ] {
        fake.computer_tells(Event::Told(told));
    }
    app.wait_for("text:It is mended.").unwrap();

    let anew = [user("Fix it."), user("Are you there?"), agent("Yes."), end];
    fake.computer_tells(Event::Told(said(4, &anew)));
    app.wait_for("text:Yes.").unwrap();
    app.wait_for("text:Are you there?").unwrap();
}
