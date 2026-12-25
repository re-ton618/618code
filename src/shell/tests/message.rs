//! What is pasted in the message box, and what the arrows bring back to it.

use nsh_core::PasteEvent;
use nsh_testing::Headless;

use super::chat::open;
use super::*;

const FIELD: &str = "label:Message";

fn typed(app: &Headless) -> &str {
    app.screen().input_text(FIELD).unwrap().unwrap()
}

fn lines(count: usize) -> String {
    let lines: Vec<_> = (1..=count).map(|at| format!("line {at}")).collect();
    lines.join("\n")
}

#[test]
fn a_long_paste_is_a_cell_over_the_field_and_is_sent_whole() {
    let mut app = open(&[8, 7]);
    app.type_text(FIELD, "Look: ").unwrap();
    app.paste(FIELD, &PasteEvent::new("a short one, ")).unwrap();
    app.paste(FIELD, &PasteEvent::new(lines(84))).unwrap();
    app.wait_for("text:Pasted, 84 lines").unwrap();
    assert_eq!(typed(&app), "Look: a short one, \u{24f5}");

    // It is there again after its tab was hidden.
    app.press("role:tab >> text:Move sessions to Redis")
        .unwrap();
    gone(&mut app, "text:Pasted, 84 lines");
    app.press("role:tab >> text:Flaky checkout test").unwrap();
    app.wait_for("text:Pasted, 84 lines").unwrap();
    app.press("label:Send").unwrap();
    gone(&mut app, "text:Pasted, 84 lines");
    // Its end shows, and the rest once that is asked for.
    app.wait_for("text:/line 84$/").unwrap();
    assert!(!app.shows("line 40"));
    app.press("label:76 more lines").unwrap();
    app.wait_for("text:/line 40\\n/").unwrap();
}

#[test]
fn a_folded_paste_opens_in_the_field_or_is_taken_out() {
    let mut app = open(&[8]);
    for _ in 0..2 {
        app.paste(FIELD, &PasteEvent::new(lines(20))).unwrap();
    }
    app.wait_for("label:Open pasted text >> nth=1").unwrap();
    app.press("label:Remove pasted text >> nth=0").unwrap();
    app.press("label:Open pasted text").unwrap();
    gone(&mut app, "label:Open pasted text");
    assert_eq!(typed(&app), lines(20));
    // The keyboard is in the field.
    app.press_char("!").unwrap();
    assert_eq!(typed(&app), format!("{}!", lines(20)));
}

#[test]
fn up_brings_back_what_was_sent_and_down_goes_on() {
    let mut app = open(&[8]);
    for text in ["First", "Then\nthis"] {
        app.type_text(FIELD, text).unwrap();
        app.submit(FIELD).unwrap();
        assert_eq!(typed(&app), "");
    }
    for (key, there) in [
        ("up", "Then\nthis"),
        ("up", "First"),
        ("up", "Flaky checkout test"),
        ("down", "First"),
        ("down", "Then\nthis"),
        ("down", ""),
        ("up", "Then\nthis"),
    ] {
        app.press_key(key).unwrap();
        assert_eq!(typed(&app), there, "{key}");
    }
    // Changed, it is a draft, which the arrows leave alone.
    app.press_char("!").unwrap();
    app.press_key("up").unwrap();
    assert_eq!(typed(&app), "Then\nthis!");
}

#[test]
fn up_works_in_a_field_that_was_only_given_the_keyboard() {
    let mut app = open(&[8]);
    app.press_key("ctrl+l").unwrap();
    app.press_key("up").unwrap();
    assert_eq!(typed(&app), "Flaky checkout test");
}

#[test]
fn the_arrows_are_the_menus_while_it_is_open() {
    let mut app = open(&[8]);
    app.type_text(FIELD, "/").unwrap();
    app.wait_for("label:Suggestions").unwrap();
    app.press_key("down").unwrap();
    app.press_key("up").unwrap();
    assert_eq!(typed(&app), "/");
}

#[test]
fn a_message_that_is_cut_in_a_line_is_as_it_was_once_unfolded() {
    let mut app = open(&[8]);
    app.paste(FIELD, &PasteEvent::new("x".repeat(3_000)))
        .unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("text:/^x+\u{2026}$/").unwrap();
    app.press("label:2200 more characters").unwrap();
    app.wait_for("text:/^x{2600}$/").unwrap();
    app.wait_for("text:/^x{400}$/").unwrap();
    assert_eq!(count(&app, "text:/x\u{2026}$/"), 0);
}
