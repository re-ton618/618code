//! Where the keyboard is once something over the window is gone: in the
//! field that had it last, if that is in sight, and else in none.

use serde_json::json;

use super::chat::open;
use super::*;
use crate::storage::SETTINGS_KEY;

const FIELD: &str = "label:Message";

/// What is typed goes in the message box.
fn is_written(app: &mut Headless, after: &str) {
    seconds(app, 1);
    let before = app.screen().input_text(FIELD).unwrap().unwrap().to_owned();
    app.press_char("x").unwrap();
    let now = app.screen().input_text(FIELD).unwrap().unwrap();
    assert_eq!(now, format!("{before}x"), "after {after}");
}

#[test]
fn it_goes_back_to_the_message_box_as_things_close() {
    // At rest, and with an agent at work, whose box folds away meanwhile.
    for thread in [8, 1] {
        let mut app = open(&[thread]);
        app.set_viewport(size(px(1440.0), px(900.0))).unwrap();
        app.type_text(FIELD, "One").unwrap();
        app.press_key("ctrl+k").unwrap();
        app.press_key("escape").unwrap();
        is_written(&mut app, "the search");

        for cell in [
            "File",
            "Choose a profile for a new thread",
            "Open tab",
            "Active threads",
            "Switch thread",
            "Context",
            "Usage limits",
            "Model",
            "/^Permission/",
        ] {
            let cell = format!("label:{cell} >> nth=0");
            app.press(&cell).unwrap();
            seconds(&mut app, 1);
            app.press_key("escape").unwrap();
            is_written(&mut app, &cell);
        }
        // Pressed again, the cell closes it as well.
        app.press("label:Context >> nth=0").unwrap();
        seconds(&mut app, 1);
        app.press("label:Context >> nth=0").unwrap();
        is_written(&mut app, "a second press");

        app.press("label:Terminals").unwrap();
        app.wait_for("label:Hide the terminal").unwrap();
        seconds(&mut app, 1);
        app.press_at("label:Hide the terminal", point(px(4.0), px(4.0)))
            .unwrap();
        is_written(&mut app, "a terminal");
    }
}

#[test]
fn what_was_chosen_or_pressed_meanwhile_keeps_it() {
    let mut app = open(&[8]);
    let typed = |app: &Headless| app.screen().input_text(FIELD).unwrap().unwrap().to_owned();
    app.type_text(FIELD, "One").unwrap();
    app.press("label:File").unwrap();
    app.press("text:Compact while working").unwrap();
    is_written(&mut app, "a choice that opens nothing");

    // A question over the window has it, and Escape is its.
    app.press("label:File").unwrap();
    app.press("text:Quit").unwrap();
    app.wait_for("text:Quit and stop the agents?").unwrap();
    seconds(&mut app, 1);
    let before = typed(&app);
    drop(app.press_char("y"));
    assert_eq!(typed(&app), before);
    app.press_key("escape").unwrap();
    gone(&mut app, "text:Quit and stop the agents?");
    is_written(&mut app, "a question that was opened from the menu");

    // Another field that was pressed as one closed.
    app.type_text(FIELD, "!").unwrap();
    let before = typed(&app);
    app.press("label:File").unwrap();
    seconds(&mut app, 1);
    app.type_text("label:Search threads", "y").unwrap();
    seconds(&mut app, 1);
    app.press_char("z").unwrap();
    assert_eq!(typed(&app), before);
}

/// What is in these fields.
fn all_typed<const N: usize>(app: &Headless, fields: [&str; N]) -> [String; N] {
    fields.map(|field| app.screen().input_text(field).unwrap().unwrap().to_owned())
}

#[test]
fn it_goes_back_to_whichever_field_had_it_last() {
    const FIND: &str = "label:Find in the thread";
    let mut app = open(&[8]);
    app.set_viewport(size(px(1440.0), px(900.0))).unwrap();
    app.type_text(FIELD, "One").unwrap();
    app.press_key("ctrl+f").unwrap();
    app.wait_for(FIND).unwrap();
    seconds(&mut app, 1);
    app.press_char("a").unwrap();
    app.press("label:Usage limits").unwrap();
    seconds(&mut app, 1);
    app.press_key("escape").unwrap();
    seconds(&mut app, 1);
    app.press_char("b").unwrap();
    assert_eq!(all_typed(&app, [FIELD, FIND]), ["One", "ab"]);

    app.press("label:Terminals").unwrap();
    app.wait_for("label:Hide the terminal").unwrap();
    seconds(&mut app, 1);
    app.press_at("label:Hide the terminal", point(px(4.0), px(4.0)))
        .unwrap();
    seconds(&mut app, 1);
    app.press_char("c").unwrap();
    assert_eq!(all_typed(&app, [FIELD, FIND]), ["One", "abc"]);

    // The search too, and what had it before that once it is left.
    app.type_text("label:Search threads", "d").unwrap();
    app.press("label:File").unwrap();
    seconds(&mut app, 1);
    app.press_key("escape").unwrap();
    seconds(&mut app, 1);
    app.press_char("e").unwrap();
    let all = [FIELD, FIND, "label:Search threads"];
    assert_eq!(all_typed(&app, all), ["One", "abc", "de"]);
    app.press_key("escape").unwrap();
    seconds(&mut app, 1);
    app.press_char("f").unwrap();
    assert_eq!(all_typed(&app, all), ["One", "abcf", ""]);
}

#[test]
fn a_field_that_gets_it_back_goes_on_where_it_was() {
    let mut app = open(&[8]);
    app.set_viewport(size(px(1440.0), px(900.0))).unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Profiles").unwrap();
    // They show it in another way once they are left, but not then.
    for (field, before, letter) in [
        ("label:Profile name >> nth=0", "Night ", "s"),
        ("label:Warn at, in dollars >> nth=0", ".5", "2"),
        ("label:Warn at, in dollars >> nth=0", "1", "2"),
    ] {
        app.clear(field).unwrap();
        app.type_text(field, before).unwrap();
        app.press("label:Usage limits").unwrap();
        seconds(&mut app, 1);
        app.press_key("escape").unwrap();
        seconds(&mut app, 1);
        app.press_char(letter).unwrap();
        assert_eq!(all_typed(&app, [field]), [format!("{before}{letter}")]);
    }
}

#[test]
fn the_search_goes_on_after_a_terminal() {
    let mut app = open(&[8]);
    app.set_viewport(size(px(1440.0), px(900.0))).unwrap();
    app.type_text(FIELD, "One").unwrap();
    app.type_text("label:Search threads", "wi").unwrap();
    app.press("label:Terminals").unwrap();
    app.wait_for("label:Hide the terminal").unwrap();
    seconds(&mut app, 1);
    app.press_at("label:Hide the terminal", point(px(4.0), px(4.0)))
        .unwrap();
    seconds(&mut app, 1);
    app.press_char("c").unwrap();
    assert_eq!(
        all_typed(&app, [FIELD, "label:Search threads"]),
        ["One", "wic"]
    );
    // Left, it has it no more.
    app.press_key("escape").unwrap();
    is_written(&mut app, "the search");
}

#[test]
fn nothing_under_an_open_terminal_gets_it() {
    let kept = json!({ "when_closed": "ask" }).to_string();
    let storage = MemoryStorage::new([(SETTINGS_KEY.to_owned(), kept)]);
    let mut app = start_on(storage, Arc::<Fake>::default(), false);
    app.type_text(FIELD, "One").unwrap();
    app.press("label:Terminals").unwrap();
    app.wait_for("label:Hide the terminal").unwrap();
    seconds(&mut app, 1);
    app.press_window_close("main").unwrap();
    app.wait_for("label:Keep running").unwrap();
    seconds(&mut app, 1);
    app.press_key("escape").unwrap();
    gone(&mut app, "label:Keep running");
    seconds(&mut app, 1);
    drop(app.press_char("x"));
    assert_eq!(all_typed(&app, [FIELD]), ["One"]);
}

#[test]
fn who_went_to_a_cell_by_the_keyboard_goes_on_from_there() {
    let mut app = open(&[8]);
    app.type_text(FIELD, "One").unwrap();
    // Past the permission.
    app.press_key("shift+tab").unwrap();
    app.press_key("shift+tab").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("label:Models").unwrap();
    app.press_key("escape").unwrap();
    gone(&mut app, "label:Models");
    seconds(&mut app, 1);
    let before = app.screen().input_text(FIELD).unwrap().unwrap().to_owned();
    drop(app.press_char("x"));
    assert_eq!(app.screen().input_text(FIELD).unwrap().unwrap(), before);
}
