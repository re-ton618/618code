//! Where the keyboard is once something over the window is gone: in the
//! message box, if it was there.

use super::chat::open;
use super::*;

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

#[test]
fn who_went_to_a_cell_by_the_keyboard_goes_on_from_there() {
    let mut app = open(&[8]);
    app.type_text(FIELD, "One").unwrap();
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
