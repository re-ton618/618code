//! The menu over the message box, on a folder that is really there: its
//! keys, and what is taken.

use nsh_testing::{Headless, TouchAction, TouchPointer};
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

#[test]
fn what_is_left_closes_the_menu_and_typing_opens_it_again() {
    let folder = folder("hints-left");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@ma").unwrap();
    app.wait_for(MENU).unwrap();
    // As NSH tells of a press elsewhere, and of a window that is left: the
    // field has the keyboard still.
    let target = FIELD.to_owned();
    let down = TouchAction::Down {
        target,
        position: None,
    };
    let actions = vec![down, TouchAction::Up];
    app.touch(&[TouchPointer::new(0, actions)]).unwrap();
    gone(&mut app, MENU);
    app.type_text(FIELD, "p").unwrap();
    app.wait_for(MENU).unwrap();
}

#[test]
fn enter_sends_what_names_a_file_and_what_hardly_fits_one() {
    let files = [
        ("src/main.rs", "\n"),
        ("src/theme.rs", "\n"),
        (".env", "\n"),
        (".env.example", "\n"),
        (".gitignore", ".env\n"),
        ("a b.md", "\n"),
    ];
    let folder = Folder::repository("hints-enter", &files);
    for (text, becomes) in [
        ("Explain @src/", None),
        ("Read @.env", None),
        ("Read @src/main.rs", None),
        ("Read @\"a b.md", None),
        // In `theme`, and the letters of `src/main`.
        ("Ask @hem", None),
        ("Ask @smn", None),
        ("Read @ma", Some("Read @src/main.rs ")),
        ("Read @exam", Some("Read @.env.example ")),
        ("Explain @sr", Some("Explain @src/")),
    ] {
        let (mut app, _) = app_in(&folder);
        app.type_text(FIELD, text).unwrap();
        app.wait_for(MENU).unwrap();
        app.press_key("enter").unwrap();
        match becomes {
            None => app.wait_for("label:Working").expect(text),
            Some(becomes) => app.wait_for(&format!("text:{becomes}")).expect(text),
        }
    }
    // Tab takes it all the same, and so does Enter after an arrow.
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@hem").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("tab").unwrap();
    assert_eq!(typed(&app), "@src/theme.rs ");
    app.type_text(FIELD, "@hem").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    assert_eq!(typed(&app), "@src/theme.rs @src/theme.rs ");
}

#[test]
fn an_enter_that_is_held_takes_and_does_not_send() {
    let folder = folder("hints-held");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "Explain @ma").unwrap();
    app.wait_for(MENU).unwrap();
    app.hold_key("enter", 6).unwrap();
    seconds(&mut app, 2);
    assert_eq!(typed(&app), "Explain @src/map.rs ");
    // Pressed anew, it sends; at once after another pick, too.
    app.type_text(FIELD, "and @ma").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("enter").unwrap();
    gone(&mut app, MENU);
    app.press_key("enter").unwrap();
    app.wait_for("label:Working").unwrap();
    assert_eq!(typed(&app), "");
}

#[test]
fn escape_holds_while_an_input_method_composes() {
    let folder = folder("hints-escaped");
    let (mut app, _) = app_in(&folder);
    app.type_text(FIELD, "@m").unwrap();
    app.wait_for(MENU).unwrap();
    app.press_key("escape").unwrap();
    app.compose(FIELD, "a").unwrap();
    app.compose(FIELD, "").unwrap();
    app.type_text(FIELD, "a").unwrap();
    seconds(&mut app, 1);
    assert_eq!(count(&app, MENU), 0);
}

#[test]
fn the_menu_leaves_the_answers_of_an_approval_in_sight() {
    let mut app = chat::open(&[2]);
    let allow = "label:Allow once";
    app.wait_for(allow).unwrap();
    // The conversation is longer than its tab.
    app.set_viewport(size(px(700.0), px(420.0))).unwrap();
    seconds(&mut app, 1);
    app.type_text(FIELD, "/").unwrap();
    app.wait_for(MENU).unwrap();
    seconds(&mut app, 1);
    assert!(bounds(&app, allow).bottom() <= bounds(&app, MENU).top());
    app.press_key("down").unwrap();
    app.press(allow).unwrap();
    gone(&mut app, allow);
}

#[test]
fn the_chosen_row_is_in_sight_where_there_is_little_room() {
    let names: Vec<_> = (0..20).map(|at| format!("file{at:02}.rs")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), "\n")).collect();
    let folder = Folder::repository("hints-room", &files);
    let (mut app, _) = app_in(&folder);
    app.set_viewport(size(px(560.0), px(360.0))).unwrap();
    app.type_text(FIELD, &"\n".repeat(7)).unwrap();
    app.type_text(FIELD, "@fi").unwrap();
    app.wait_for(MENU).unwrap();
    seconds(&mut app, 1);
    assert!(bounds(&app, MENU).bottom() <= bounds(&app, FIELD).top());
    for name in &names[1..12] {
        app.press_key("down").unwrap();
        seconds(&mut app, 1);
        let menu = bounds(&app, MENU);
        let row = bounds(&app, &format!("label:{name}"));
        let in_sight = menu.top() <= row.top() && row.bottom() <= menu.bottom();
        assert!(in_sight, "{name}: {row:?} in {menu:?}");
    }
}
