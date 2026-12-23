//! The menu over the message box, on a folder that is really there: its
//! keys, and what is taken.

use nsh_testing::Headless;
use serde_json::json;

use super::folder::app_in;
use super::*;
use crate::testing::Folder;

const FIELD: &str = "label:Message";
const MENU: &str = "label:Suggestions";

fn folder(name: &str) -> Folder {
    let files = [
        ("src/main.rs", "fn main() {}\n"),
        ("src/map.rs", "\n"),
        ("read me.md", "\n"),
    ];
    Folder::repository(name, &files)
}

fn typed(app: &Headless) -> &str {
    app.screen().input_text(FIELD).unwrap().unwrap()
}

#[test]
fn a_file_is_picked_from_the_keyboard() {
    let folder = folder("hints-keys");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "Look at @ma").unwrap();
    app.wait_for("label:src/map.rs").unwrap();
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for_gone(MENU, SOON).unwrap();
    // Taken, not sent; the caret is after it.
    assert_eq!(typed(&app), "Look at @src/main.rs ");
    app.press_char("x").unwrap();
    assert_eq!(typed(&app), "Look at @src/main.rs x");

    // In a folder one goes on, in the quotes a space asks for.
    app.type_text(FIELD, " @src").unwrap();
    app.wait_for("label:src").unwrap();
    app.press_key("tab").unwrap();
    app.wait_for("label:src/map.rs").unwrap();
    assert!(typed(&app).ends_with(" @src/"));
    app.press_key("tab").unwrap();
    app.type_text(FIELD, "@me").unwrap();
    app.wait_for("label:read me.md").unwrap();
    app.press_key("tab").unwrap();
    gone(&mut app, MENU);
    assert!(typed(&app).ends_with(" @\"read me.md\" "));
}

#[test]
fn a_press_takes_a_file_and_leaves_the_keyboard_in_the_field() {
    let folder = folder("hints-press");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@").unwrap();
    app.wait_for("label:src/map.rs").unwrap();
    app.press("label:src/map.rs").unwrap();
    gone(&mut app, MENU);
    app.press_char("y").unwrap();
    assert_eq!(typed(&app), "@src/map.rs y");
}

#[test]
fn escape_and_nothing_found_leave_the_keys_to_the_field() {
    let folder = folder("hints-escape");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@ma").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("escape").unwrap();
    gone(&mut app, MENU);
    // The field has the keyboard still, and a new line is one.
    app.press_key("shift+enter").unwrap();
    assert_eq!(typed(&app), "@ma\n");
    app.type_text(FIELD, "@zzz").unwrap();
    seconds(&mut app, 1);
    assert_eq!(count(&app, MENU), 0);
    app.press_key("enter").unwrap();
    app.wait_for("label:Working").unwrap();
    assert_eq!(typed(&app), "");
}

#[test]
fn an_input_method_that_composes_keeps_its_keys() {
    let folder = folder("hints-compose");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@ma").unwrap();
    app.wait_for(MENU).unwrap();
    app.compose(FIELD, "ni").unwrap();
    gone(&mut app, MENU);
    app.compose(FIELD, "").unwrap();
    app.type_text(FIELD, "p").unwrap();
    app.wait_for(MENU).unwrap();
}

#[test]
fn a_command_is_offered_at_the_start_and_an_app_s_own_leaves_nothing() {
    let folder = folder("hints-commands");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "/").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("enter").unwrap();
    gone(&mut app, MENU);
    assert_eq!(typed(&app), "");
}

#[test]
fn the_skills_are_offered_after_the_command_that_asks_for_them() {
    let (mut app, fake) = agents::app(false);
    app.press(&format!("label:{}", agents::AUDIO)).unwrap();
    app.type_text(FIELD, "/").unwrap();
    app.wait_for(MENU).unwrap();
    // A process of its own is asked, once.
    app.wait_until("it is asked", SOON, |_| fake.started() == 1)
        .unwrap();
    let command = |name, source| json!({ "name": name, "source": source });
    let commands = [
        command("compact", "builtin"),
        command("skill:greet", "skill"),
        command("skill:tidy", "skill"),
    ];
    fake.says(json!({ "type": "available_commands_update", "commands": commands }));
    app.wait_for("label:compact").unwrap();
    app.type_text(FIELD, "skill").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("label:skill:greet").unwrap();
    assert_eq!(typed(&app), "/skill:");
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    gone(&mut app, MENU);
    assert_eq!(typed(&app), "/skill:tidy ");
}
