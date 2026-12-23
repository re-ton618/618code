//! The chat and its composer, headless: what they show and do. How they
//! look needs a real host (`scripts/headless.sh`).

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};

use super::{SOON, bounds, count, gone, seconds, start, tear_off};
use crate::storage::{LAYOUT_KEY, SETTINGS_KEY};

/// The app with the tabs of these threads open, the first in front.
fn open(threads: &[u32]) -> Headless {
    open_with(threads, "compact")
}

/// The same, with composers that are so while their threads work.
fn open_with(threads: &[u32], composer: &str) -> Headless {
    let tabs: Vec<_> = threads.iter().map(|id| format!("thread-{id}")).collect();
    let layout = format!(
        r#"{{"windows":[{{"id":0,"layout":"h(t({}))","focus":"{}","sidebar":{{"shown":false,"share":0.18}}}}]}}"#,
        tabs.join(",")
            .replacen(&tabs[0], &format!("{}*", tabs[0]), 1),
        tabs[0],
    );
    let settings = format!(r#"{{"working_composer":"{composer}"}}"#);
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
    // What was allowed goes on, and tells what it does as it does it.
    app.wait_for("label:Running cargo test audio::decoder")
        .unwrap();
    app.wait_for("label:Ran cargo test audio::decoder").unwrap();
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

#[test]
fn an_address_in_a_message_is_text_and_no_link() {
    let mut app = open(&[4]);
    app.type_text("label:Message", "[docs](https://nsh.dev)")
        .unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("text:/^docs/").unwrap();
    assert!(app.press("text:docs").is_err());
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
fn a_reset_shows_the_first_conversation_in_the_chat_that_is_open() {
    let mut app = open(&[2, 7]);
    let ran = "label:Ran cargo test audio::decoder";
    app.wait_for("label:Allow once").unwrap();
    let before = count(&app, ran);
    app.press("label:Allow once").unwrap();
    seconds(&mut app, 12);
    assert_eq!(count(&app, ran), before + 1);
    app.right_click("role:tab >> text:Move sessions to Redis")
        .unwrap();
    app.press("text:Split right").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Simulation").unwrap();
    assert!(app.shows("Allowed"));
    app.press("label:Reset").unwrap();
    app.wait_for("text:Wants to run a command").unwrap();
    assert_eq!(count(&app, ran), before);
    // It can be allowed again, and goes on as it did.
    app.press("label:Allow once").unwrap();
    seconds(&mut app, 12);
    assert_eq!(count(&app, ran), before + 1);
}

#[test]
fn a_chat_goes_on_in_a_window_of_its_own() {
    let mut app = open(&[3, 7]);
    let file = "label:/^ src\\/axis\\/linear.rs$/";
    app.wait_for("text:2 files changed").unwrap();
    let last = count(&app, "label:Finished") - 1;
    app.press(&format!("label:Finished >> nth={last}")).unwrap();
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
    app.wait_for("label:Stopped").unwrap();
    app.press_window_close("window-1").unwrap();
    app.press("role:tab >> text:Chart axis").unwrap();
    app.wait_for("label:Stopped").unwrap();
}

#[test]
fn messages_queue_in_either_composer_and_can_be_taken_out() {
    for composer in ["compact", "full"] {
        let mut app = open_with(&[1], composer);
        for text in ["Then the docs", "Then the changelog"] {
            app.type_text("label:Message", text).unwrap();
            app.press("label:Send").unwrap();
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
        app.wait_for("label:Stopped").unwrap();
        assert_eq!(count(&app, "label:Remove"), 0, "{composer}");
        assert_eq!(
            app.screen().input_text("label:Message").unwrap(),
            Some("Then the changelog"),
            "{composer}"
        );
    }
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

    // Typed in, it stays open until that is sent, and is then a line that
    // tells what waits.
    app.type_text("label:Message", "And the docs").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert!(bounds(&app, "label:Send").size.height.0 > small);
    app.submit("label:Message").unwrap();
    app.run_for(Duration::from_millis(100)).unwrap();
    assert_eq!(height(&app), small);
    app.wait_for("text:1 queued").unwrap();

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
    assert!(bounds(&app, "label:Send").size.height > small);
    // A press there reaches the cell: nothing is over it.
    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
}

#[test]
fn a_composer_that_is_always_whole_leaves_the_conversation_to_say_it_works() {
    let mut app = open_with(&[1], "full");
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
    for (cell, item) in [("Model", "label:Sonnet"), ("Folder", "text:lattice")] {
        app.press(&format!("label:{cell}")).unwrap();
        app.hover("role:tab >> text:Fix login").unwrap();
        seconds(&mut app, 1);
        assert_eq!(bounds(&app, "label:Stop").size.height, open, "{cell}");
        app.wait_for(item).unwrap();
        // Closed, it lets go of the composer too.
        app.press_key("escape").unwrap();
        seconds(&mut app, 1);
        assert!(bounds(&app, "label:Stop").size.height < open, "{cell}");
        app.hover("label:Working").unwrap();
        seconds(&mut app, 1);
    }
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
    app.press("label:Attach a file").unwrap();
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
    let row = "label:Read src/auth/callback.ts";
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
    app.wait_for("text:2 files changed").unwrap();
    let file = "label:/^ src\\/axis\\/linear.rs$/";
    assert_eq!(count(&app, file), 0);
    let last = count(&app, "label:Finished") - 1;
    app.press(&format!("label:Finished >> nth={last}")).unwrap();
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
    app.wait_for("label:/^Finished/").unwrap();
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
fn the_microphone_listens_for_one_composer() {
    let mut app = open(&[3, 7]);
    app.press("label:Dictate").unwrap();
    app.wait_for("label:Listening").unwrap();
    app.press("role:tab >> text:Move sessions to Redis")
        .unwrap();
    gone(&mut app, "label:Listening");
    app.press("role:tab >> text:Chart axis").unwrap();
    app.press("label:Stop listening").unwrap();
    app.wait_for("label:Dictate").unwrap();
    assert_eq!(count(&app, "label:Listening"), 0);
}
