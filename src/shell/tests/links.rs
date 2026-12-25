//! Links in what an agent writes, pressed and dragged over. No browser is
//! here: the test keeps what was to be opened.

use std::sync::{Arc, Mutex};

use nsh_core::prelude::*;
use nsh_testing::{DragOptions, Headless};

use super::agents::{AUDIO, FRAME, app, chunk, drawn, send};
use super::{count, gone, seconds};

/// The app with an answer that says `text`.
fn says(text: &str) -> Headless {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Where is it?");
    fake.says(chunk(text));
    app.wait_for("text:/It is in/").unwrap();
    seconds(&mut app, 1);
    app
}

#[test]
fn a_link_that_is_pressed_opens_once() {
    let mut app = says("It is in [the docs](https://docs.rs/a) for all.");
    app.press("text:the docs").unwrap();
    seconds(&mut app, 1);
    assert_eq!(app.screen().opened_urls(), ["https://docs.rs/a"]);
}

#[test]
fn a_link_is_one_still_where_words_are_marked_in_it() {
    let mut app = says("It is in [the docs](https://docs.rs/a) for all.");
    app.press_key("ctrl+f").unwrap();
    app.type_text("label:Find in the thread", "in the docs")
        .unwrap();
    app.wait_for("text:1 of 1").unwrap();
    app.press("text:the docs").unwrap();
    seconds(&mut app, 1);
    assert_eq!(app.screen().opened_urls(), ["https://docs.rs/a"]);
}

#[test]
fn a_double_press_opens_a_link_once() {
    let mut app = says("It is in [the docs](https://docs.rs/a) or [the book](https://b.rs/).");
    app.press("text:the docs").unwrap();
    app.press("text:the docs").unwrap();
    assert_eq!(app.screen().opened_urls().len(), 1);
    // Another one, or the same a while later, is meant.
    app.press("text:the book").unwrap();
    assert_eq!(app.screen().opened_urls().len(), 2);
    seconds(&mut app, 1);
    app.press("text:the book").unwrap();
    let opened = ["https://docs.rs/a", "https://b.rs/", "https://b.rs/"];
    assert_eq!(app.screen().opened_urls(), opened);
}

#[test]
fn text_selected_across_a_link_opens_nothing() {
    let mut app = says("It is in [the docs of the decoder](https://docs.rs/a) for all.");
    let mut drag = |from: &str, by: f32| {
        let by = point(px(by), px(0.0));
        app.drag(from, by, DragOptions::default()).unwrap();
        // The message box would take the key that copies.
        app.press_key("escape").unwrap();
        app.press_key("ctrl+c").unwrap();
        let screen = app.screen();
        let copied = screen.clipboard().unwrap_or_default().to_owned();
        (copied, screen.opened_urls().to_vec())
    };
    // From the middle of the line back over all of the link.
    let (copied, opened) = drag("text:/It is in/", -400.0);
    assert!(copied.contains("the docs of"), "{copied}");
    assert!(opened.is_empty());
    // From the link itself.
    for by in [40.0, -200.0] {
        assert!(drag("text:the docs of the decoder", by).1.is_empty());
    }
    // A hand that shakes as it presses drags nothing.
    let (_, opened) = drag("text:the docs of the decoder", 2.0);
    assert_eq!(opened, ["https://docs.rs/a"]);
}

#[test]
fn nothing_but_the_web_and_mail_opens() {
    let mut app = says(
        "It is in [a file](file:///etc/passwd), [a script](javascript:alert(1)), \
         [the project](src/a.rs) or [a letter](mailto:a@b.c).",
    );
    for dead in ["a file", "a script", "the project"] {
        // Such a one is part of the text around it.
        assert!(app.press(&format!("text:{dead}")).is_err(), "{dead}");
    }
    app.press("text:a letter").unwrap();
    seconds(&mut app, 1);
    assert_eq!(app.screen().opened_urls(), ["mailto:a@b.c"]);
}

#[test]
fn an_answer_that_names_files_streams_in_as_any_other() {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Where is it?");
    fake.says(chunk(
        "See [one](src/one.rs).\n\n- [two](src/two.rs)\n\nIt is in",
    ));
    app.wait_for("text:/It is in/").unwrap();
    seconds(&mut app, 1);
    let sizes: Arc<Mutex<Vec<usize>>> = Arc::default();
    let seen = sizes.clone();
    app.observe(move |_, batch| {
        let drawn = batch.items.iter().filter_map(drawn).count();
        seen.lock().unwrap().extend((drawn > 0).then_some(drawn));
    });
    for _ in 0..60 {
        fake.says(chunk(" and more"));
        app.run_for(FRAME).unwrap();
    }
    let mut sizes = std::mem::take(&mut *sizes.lock().unwrap());
    sizes.sort_unstable();
    assert!(sizes.len() >= 20, "{} batches", sizes.len());
    let usual = sizes[sizes.len() / 2];
    assert!(usual <= 4, "a chunk draws {usual} views");
}

#[test]
fn an_answer_has_the_apps_menu_which_copies_what_is_selected() {
    let mut app = says("It is in [the docs of the decoder](https://docs.rs/a) for all.");
    let answer = "text:/It is in/";
    app.right_click(answer).unwrap();
    app.wait_for("text:Select All").unwrap();
    // Nothing is selected that Copy could be for.
    let copies = |app: &Headless| count(app, "role:menuitem >> text:Copy");
    assert_eq!(copies(&app), 0);
    app.press_key("escape").unwrap();
    gone(&mut app, "text:Select All");

    let back = point(px(-400.0), px(0.0));
    app.drag(answer, back, DragOptions::default()).unwrap();
    app.right_click(answer).unwrap();
    app.wait_for("text:Select All").unwrap();
    assert_eq!(copies(&app), 1);
    app.press("role:menuitem >> text:Copy").unwrap();
    seconds(&mut app, 1);
    let copied = app.screen().clipboard().unwrap_or_default();
    assert!(copied.contains("the docs of"), "{copied}");
}
