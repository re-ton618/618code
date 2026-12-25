//! The chat and its composer, headless: what they show and do. How they
//! look needs a real host (`scripts/headless.sh`).

use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::{SOON, agents, bounds, count, gone, seconds, start, start_on, tear_off};
use crate::omp::process::Line;
use crate::storage::{LAYOUT_KEY, SETTINGS_KEY, WORK_KEY};
use crate::testing::Fake;

/// The app with the tabs of these threads open, the first in front.
pub(super) fn open(threads: &[u32]) -> Headless {
    open_with(threads, "")
}

/// The same, with these `settings`.
fn open_with(threads: &[u32], settings: &str) -> Headless {
    let tabs: Vec<_> = threads.iter().map(|id| format!("thread-{id}")).collect();
    let layout = format!(
        r#"{{"windows":[{{"id":0,"layout":"h(t({}))","focus":"{}","sidebar":{{"shown":false,"share":0.18}}}}]}}"#,
        tabs.join(",")
            .replacen(&tabs[0], &format!("{}*", tabs[0]), 1),
        tabs[0],
    );
    let settings = format!("{{{settings}}}");
    start(MemoryStorage::new([
        (LAYOUT_KEY.to_owned(), layout),
        (SETTINGS_KEY.to_owned(), settings),
    ]))
}

#[test]
fn an_approval_folds_to_a_row_once_it_is_given() {
    let mut app = open(&[2]);
    app.wait_for("text:Wants to run a command").unwrap();
    app.press("label:Always allow").unwrap();
    app.wait_for("label:Allowed cargo test audio::decoder")
        .unwrap();
    gone(&mut app, "text:Wants to run a command");
    assert_eq!(count(&app, "label:Always allow"), 0);
}

#[test]
fn a_question_is_answered_by_a_choice_or_in_words() {
    let mut app = open(&[4]);
    app.press("label:Error at once").unwrap();
    app.wait_for("label:Answered Error at once").unwrap();
    assert_eq!(count(&app, "label:Wait up to a second"), 0);

    let mut app = open(&[4]);
    app.wait_for("label:Error at once").unwrap();
    app.type_text("label:Message", "Neither, drop it").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Answered Neither, drop it").unwrap();
}

const ANSWERS: &str = "text:Answers \u{201c}Which database?\u{201d}";

#[test]
fn a_question_is_answered_in_words_though_an_approval_came_after_it() {
    let asks = |id: &str, title: &str, more: Value| {
        let mut request = json!({
            "type": "extension_ui_request", "id": id, "method": "select", "title": title,
            "options": ["Approve", "Deny"],
        });
        request
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        request
    };
    let approval = || {
        let more = json!({ "approval": true, "toolCallId": "c1" });
        asks("r1", "Allow tool: bash\nCommand: make all", more)
    };
    let fake = Arc::<Fake>::default();
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    agents::send(&mut app, &fake, agents::AUDIO, "Ask me");
    fake.says(asks("q1", "Which database?", json!({})));
    app.wait_for("text:Which database?").unwrap();
    // It is read first.
    seconds(&mut app, 1);
    app.type_text("label:Message", "Neither").unwrap();
    // The box says what comes of what is in it, and has no other way for it.
    app.wait_for(ANSWERS).unwrap();
    fake.says(approval());
    app.wait_for("label:Allow once").unwrap();
    app.wait_for(ANSWERS).unwrap();
    assert_eq!(count(&app, "label:Steer") + count(&app, "label:Queue"), 0);
    app.press("label:Send").unwrap();
    app.wait_for("label:Answered Neither").unwrap();
    let answer = json!({ "type": "extension_ui_response", "id": "q1", "value": "Neither" });
    assert_eq!(fake.told(), [Line::Json(answer)]);
    // What is to be allowed waits still.
    assert_eq!(count(&app, "label:Allow once"), 1);
    assert_eq!(count(&app, ANSWERS), 0);
}

#[test]
fn a_message_answers_a_question_that_came_meanwhile_only_once_that_was_told() {
    let fake = Arc::<Fake>::default();
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    agents::send(&mut app, &fake, agents::AUDIO, "Ask me");
    app.type_text("label:Message", "Neither").unwrap();
    fake.says(json!({
        "type": "extension_ui_request", "id": "q1", "method": "select",
        "title": "Which database?", "options": ["Approve", "Deny"],
    }));
    let question = "\u{201c}Which database?\u{201d}";
    let line = format!("text:Written as a message, not to answer {question}");
    app.wait_for(&line).unwrap();
    seconds(&mut app, 1);
    app.press_key("enter").unwrap();
    app.wait_for(&format!("text:Not sent yet: Enter now answers {question}"))
        .unwrap();
    assert_eq!(count(&app, "label:Answered Neither"), 0);
    seconds(&mut app, 1);
    app.press_key("enter").unwrap();
    app.wait_for("label:Answered Neither").unwrap();
}

#[test]
fn copy_puts_the_code_on_the_clipboard_and_says_so() {
    let mut app = open(&[3]);
    app.press("label:Copy >> nth=0").unwrap();
    let copied = app.screen().clipboard().unwrap().to_owned();
    assert!(copied.starts_with("fn round_step"), "{copied}");
    assert!(copied.ends_with('}'), "{copied}");
    app.wait_for("text:Copied").unwrap();
    gone(&mut app, "text:Copied");
}

#[test]
fn a_chat_goes_on_in_a_window_of_its_own() {
    let mut app = open(&[3, 7]);
    let file = "label:/^ src\\/axis\\/linear.rs$/";
    app.press("label:/^Turn: .*2 files$/").unwrap();
    app.wait_for(file).unwrap();
    app.type_text("label:Message", "And the time").unwrap();
    tear_off(&mut app, "Chart axis");
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);
    seconds(&mut app, 1);
    // What was unfolded and typed came along; the main window shows the
    // thread that was behind it.
    app.wait_for(file).unwrap();
    app.wait_for("label:Retry").unwrap();
    assert_eq!(count(&app, "label:Message"), 2);
    let field = (0..2)
        .map(|at| format!("label:Message >> nth={at}"))
        .find(|field| app.screen().input_text(field).unwrap() == Some("And the time"))
        .expect("its draft is in its window");

    app.type_text(&field, " axis?").unwrap();
    app.submit(&field).unwrap();
    app.wait_for("label:Working").unwrap();
    app.press("label:Stop").unwrap();
    app.wait_for("text:Stopped").unwrap();
    app.press_window_close("window-1").unwrap();
    app.press("role:tab >> text:Chart axis").unwrap();
    app.wait_for("text:Stopped").unwrap();
}

#[test]
fn messages_queue_in_either_composer_and_can_be_taken_out() {
    for composer in ["compact", "full"] {
        let settings = format!(r#""working_composer":"{composer}","sending":"queue""#);
        let mut app = open_with(&[1], &settings);
        for text in ["Then the docs", "Then the changelog"] {
            app.type_text("label:Message", text).unwrap();
            app.press("label:Queue").unwrap();
            app.wait_for(&format!("text:{text}")).unwrap();
        }
        // The field is empty again: the cell stops the turn.
        app.wait_for("label:Stop").unwrap();
        app.hover("label:Working").unwrap();
        seconds(&mut app, 1);
        app.press("label:Remove >> nth=0").unwrap();
        gone(&mut app, "text:Then the docs");
        assert!(app.shows("Then the changelog"), "{composer}");

        // What waits goes back to the field as the turn is stopped.
        app.press("label:Stop >> nth=0").unwrap();
        app.wait_for("text:Stopped").unwrap();
        assert_eq!(count(&app, "label:Remove"), 0, "{composer}");
        assert_eq!(
            app.screen().input_text("label:Message").unwrap(),
            Some("Then the changelog"),
            "{composer}"
        );
    }
}

#[test]
fn a_message_to_a_thread_that_works_goes_either_way() {
    let mut app = open(&[1]);
    // Nothing is typed: there is only the stop.
    app.wait_for("label:Stop").unwrap();
    assert_eq!(count(&app, "label:Queue") + count(&app, "label:Steer"), 0);
    app.type_text("label:Message", "Then the docs").unwrap();
    app.wait_for("label:Steer").unwrap();
    app.press("label:Queue").unwrap();
    app.wait_for("text:NEXT").unwrap();
    app.type_text("label:Message", "Then the changelog")
        .unwrap();
    app.press_key("ctrl+enter").unwrap();
    app.wait_for("text:THEN").unwrap();
    assert_eq!(count(&app, "label:Steer now"), 2);

    // A command is for the agent itself, and waits.
    app.type_text("label:Message", "/compact").unwrap();
    app.wait_for("label:Queue").unwrap();
    assert_eq!(count(&app, "label:Steer"), 0);
}

#[test]
fn a_composer_makes_room_while_its_thread_works_and_opens_when_used() {
    let mut app = open(&[1, 3]);
    let stop = "label:Stop";
    let height = |app: &Headless| bounds(app, stop).size.height.0;
    app.wait_for("label:Working").unwrap();
    seconds(&mut app, 1);
    let small = height(&app);
    // The room the conversation has ends over the line, and stays so while
    // the composer is open over it.
    let line = bounds(&app, "label:Working");

    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    assert!(height(&app) > small, "it opens under the pointer");
    assert_eq!(bounds(&app, "label:Working"), line);
    app.hover("role:tab >> text:Fix login").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert!(
        height(&app) > small,
        "it waits for the pointer to come back"
    );
    app.run_for(Duration::from_millis(500)).unwrap();
    assert_eq!(height(&app), small);

    // Typed in, it stays open, and sending leaves it open while it keeps
    // the keyboard. Left, it folds to the line that tells what waits.
    app.type_text("label:Message", "And the docs").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert!(bounds(&app, "label:Steer").size.height.0 > small);
    app.submit("label:Message").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert!(
        height(&app) > small,
        "it stays open when sent from the keyboard"
    );
    app.press_key("tab").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert_eq!(height(&app), small);
    // What waits is in the composer, which opens under the pointer.
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    app.wait_for("text:And the docs").unwrap();

    // At rest it is whole: the end of the turn brings it back.
    app.press(stop).unwrap();
    app.wait_for_gone("label:Working", SOON).unwrap();
    assert!(bounds(&app, "label:Send").size.height.0 > small);
}

#[test]
fn a_composer_never_opens_over_the_answers_of_an_approval() {
    let mut app = open(&[2]);
    app.wait_for("label:Allow once").unwrap();
    seconds(&mut app, 1);
    let small = bounds(&app, "label:Stop").size.height;
    app.type_text("label:Message", "And then the MP3s").unwrap();
    seconds(&mut app, 1);
    assert!(bounds(&app, "label:Steer").size.height > small);
    // A press there reaches the cell: nothing is over it.
    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
}

#[test]
fn what_holds_the_composer_open_leaves_the_answers_of_an_approval_in_view() {
    let thread = json!({
        "id": 1, "title": "Tidy up", "project": 0, "profile": 0, "model": "anthropic/opus",
        "effort": "low", "permission": "ask", "session": null, "changed_at": 0,
        "draft": "Go on", "limits": { "warn": 0.5, "stop": null }, "limit": "warning",
    });
    let work = json!({
        "projects": [{ "id": 0, "folder": "/nowhere/harbor" }],
        "threads": [thread], "next_thread": 2,
    });
    let fake = Arc::<Fake>::default();
    let storage = MemoryStorage::new([(WORK_KEY.to_owned(), work.to_string())]);
    let mut app = start_on(storage, fake.clone(), true);
    agents::send(&mut app, &fake, "Tidy up", ".");
    app.set_viewport(size(px(700.0), px(500.0))).unwrap();
    fake.says(agents::chunk(&"A line of it.\n\n".repeat(40)));
    seconds(&mut app, 1);
    // The strip is all of its row while the composer is over its line.
    let close = bounds(&app, "label:Dismiss");
    assert!(close.size.height.0 >= 24.0, "{close:?}");

    fake.says(json!({
        "type": "extension_ui_request", "id": "r1", "method": "select", "approval": true,
        "title": "Allow tool: bash\nCommand: make all", "toolCallId": "c1",
        "options": ["Approve", "Approve bash for this session", "Deny"],
    }));
    app.wait_for("label:Deny").unwrap();
    app.press_key("tab").unwrap();
    app.hover("role:tab >> text:Tidy up").unwrap();
    seconds(&mut app, 2);
    let is_free = |app: &Headless| {
        let deny = bounds(app, "label:Deny");
        let strip = bounds(app, "label:Dismiss");
        assert!(
            deny.origin.y.0 + deny.size.height.0 <= strip.origin.y.0,
            "{deny:?} is under {strip:?}"
        );
    };
    is_free(&app);
    // With a message that waits it is taller.
    app.type_text("label:Message", "And then").unwrap();
    app.press("label:Queue").unwrap();
    app.wait_for("text:NEXT").unwrap();
    seconds(&mut app, 2);
    is_free(&app);
    app.press("label:Dismiss").unwrap();
    app.press("label:Deny").unwrap();
    gone(&mut app, "label:Deny");
}

#[test]
fn a_composer_that_is_always_whole_leaves_the_conversation_to_say_it_works() {
    let mut app = open_with(&[1], r#""working_composer":"full""#);
    app.wait_for("label:Stop").unwrap();
    let whole = bounds(&app, "label:Stop").size.height;
    app.wait_for("label:Working").unwrap();
    app.press("label:File").unwrap();
    app.press("text:Compact while working").unwrap();
    app.hover("role:tab >> text:Fix login").unwrap();
    seconds(&mut app, 1);
    assert!(bounds(&app, "label:Stop").size.height < whole);
    assert_eq!(count(&app, "label:Working"), 1);
}

#[test]
fn a_menu_of_the_composer_keeps_it_open() {
    let mut app = open(&[1]);
    app.hover("label:Working").unwrap();
    seconds(&mut app, 1);
    let open = bounds(&app, "label:Stop").size.height;
    app.press("label:Model").unwrap();
    app.hover("role:tab >> text:Fix login").unwrap();
    seconds(&mut app, 1);
    assert_eq!(bounds(&app, "label:Stop").size.height, open);
    app.wait_for("text:Sonnet").unwrap();
    // Closed, it lets go of the composer too.
    app.press_key("escape").unwrap();
    seconds(&mut app, 1);
    assert!(bounds(&app, "label:Stop").size.height < open);
}

#[test]
fn every_tab_keeps_its_own_draft() {
    let mut app = open(&[3, 7]);
    app.wait_for("label:Message").unwrap();
    assert_eq!(count(&app, "label:Message"), 1);
    app.type_text("label:Message", "And the time axis?")
        .unwrap();
    // Another tab has its own draft; the first is as it was left.
    app.press("role:tab >> text:Move sessions to Redis")
        .unwrap();
    app.wait_for("text:Try it again, but").unwrap();
    app.press("role:tab >> text:Chart axis").unwrap();
    app.wait_for("text:And the time axis?").unwrap();
    app.on_open_dialog(vec!["/home/me/screenshot.png".into()])
        .unwrap();
    app.press("label:Attach files").unwrap();
    app.wait_for("text:screenshot.png").unwrap();
    app.press("label:Send").unwrap();
    // Said with its file, and no longer in the field.
    gone(&mut app, "label:Remove file");
    assert!(app.shows("And the time axis?"));
    assert!(app.shows("screenshot.png"));
    assert_eq!(app.screen().input_text("label:Message").unwrap(), Some(""));
}

#[test]
fn what_is_unfolded_stays_so_while_another_tab_shows() {
    let mut app = open(&[4, 7]);
    let row = "label:Read src/auth/callback.ts >> nth=0";
    let read = "text:/export async function callback/";
    app.wait_for(row).unwrap();
    assert_eq!(count(&app, read), 0);
    app.press(row).unwrap();
    app.wait_for(read).unwrap();

    app.press("role:tab >> text:Move sessions to Redis")
        .unwrap();
    app.wait_for("label:Retry").unwrap();
    assert_eq!(count(&app, read), 0);
    app.press("role:tab >> text:Rate limit the token endpoint")
        .unwrap();
    app.wait_for(read).unwrap();
    app.press(row).unwrap();
    gone(&mut app, read);
}

#[test]
fn a_turn_that_failed_is_tried_again() {
    let mut app = open(&[7]);
    let why = "text:The provider is overloaded. Try again in a moment.";
    app.wait_for(why).unwrap();
    app.press("label:Retry").unwrap();
    gone(&mut app, "label:Retry");
    // It is a row like any other now, and what was typed is still there.
    app.wait_for("label:Failed").unwrap();
    app.wait_for("label:Working").unwrap();
    assert_eq!(
        app.screen().input_text("label:Message").unwrap(),
        Some("Try it again, but ")
    );
}

#[test]
fn the_end_of_a_turn_unfolds_the_files_it_changed() {
    let mut app = open(&[3]);
    let end = "label:/^Turn: .*2 files$/";
    app.wait_for(end).unwrap();
    let file = "label:/^ src\\/axis\\/linear.rs$/";
    assert_eq!(count(&app, file), 0);
    app.press(end).unwrap();
    app.wait_for(file).unwrap();
}

#[test]
fn an_empty_thread_begins_with_a_starting_point() {
    let mut app = open(&[3]);
    app.press("label:New thread").unwrap();
    app.wait_for("label:Fix the failing tests").unwrap();
    app.press("label:Google >> nth=0").unwrap();
    app.wait_for("text:/^Gemini.* effort/").unwrap();
    app.press("label:Fix the failing tests").unwrap();
    app.wait_for("role:tab >> text:Fix the failing tests")
        .unwrap();
    app.wait_for("label:Working").unwrap();
}

#[test]
fn a_thread_left_scrolled_up_offers_the_way_to_its_end() {
    let mut app = open(&[8, 7]);
    app.wait_for("label:/^Worked for/").unwrap();
    assert!(!app.shows("Jump to latest"));
    app.scroll("text:/^5h$/ >> nth=0", px(-900.0)).unwrap();
    app.wait_for("label:Jump to latest").unwrap();
    // Sending is a way to the end too.
    app.type_text("label:Message", "Once more, please").unwrap();
    app.press("label:Send").unwrap();
    gone(&mut app, "label:Jump to latest");
    app.wait_for("text:Once more, please").unwrap();
}

#[test]
fn a_command_opens_the_models_and_a_choice_gives_the_keyboard_back() {
    let mut app = open(&[8]);
    app.type_text("label:Message", "/model").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Models").unwrap();
    app.press("text:Sonnet").unwrap();
    gone(&mut app, "label:Models");
    seconds(&mut app, 1);
    // What is typed next is the message.
    app.press_key("x").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("text:x").unwrap();
}

#[test]
fn the_permission_has_a_cell_of_its_own_with_a_menu() {
    let mut app = open(&[8]);
    let holds = |app: &mut Headless, permission: &str| {
        app.wait_for(&format!("label:Permission: {permission}"))
            .unwrap();
        gone(app, "role:menuitem");
    };
    holds(&mut app, "Ask first");
    for permission in ["Accept edits", "Full access", "Ask first"] {
        app.press("label:/^Permission/").unwrap();
        app.press(&format!("text:{permission}")).unwrap();
        holds(&mut app, permission);
    }
    // A command opens it too. The keyboard is in it then, at the one that
    // holds, and goes back to the message box.
    app.type_text("label:Message", "/permission").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("role:menuitem").unwrap();
    seconds(&mut app, 1);
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    holds(&mut app, "Accept edits");
    seconds(&mut app, 1);
    app.press_key("x").unwrap();
    let typed = app.screen().input_text("label:Message").unwrap();
    assert_eq!(typed.unwrap(), "x");
}

#[test]
fn a_choice_of_any_kind_closes_what_a_command_opened() {
    let mut app = open(&[8]);
    app.type_text("label:Message", "/effort").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Models").unwrap();
    app.press("label:High").unwrap();
    gone(&mut app, "label:Models");
    // Opened by a press it stays, for more than one to be made.
    let mut app = open(&[8]);
    app.press("label:Model").unwrap();
    app.press("label:High").unwrap();
    seconds(&mut app, 1);
    assert!(count(&app, "label:Models") > 0);
}
