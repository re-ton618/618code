//! The phones' cell in the top bar, its panel and their page of Settings.

use super::*;
use crate::model::phones::{Shown, State, There};
use crate::remote::link::Way;
use crate::remote::pairing::{Key, Phone};

/// The system's clock as these apps start, in milliseconds.
const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

fn phone(number: u8, name: &str, last_seen: i64) -> Phone {
    Phone {
        key: Key([number; 32]),
        name: name.to_owned(),
        since: NOW - 48 * HOUR,
        last_seen,
    }
}

fn started(phones: State) -> Headless {
    let fake = Arc::new(Fake::default());
    *fake.phones.lock().unwrap() = phones;
    start_on(MemoryStorage::new(None), fake, false)
}

fn code(text: &'static str) -> Shown {
    Shown::Code {
        text: text.into(),
        until: 600_000,
    }
}

/// One that is there, and one that is not.
fn two() -> State {
    let there = There {
        way: Way {
            direct: true,
            takes: 23,
            ..Way::default()
        },
        in_front: true,
        ..There::default()
    };
    State {
        paired: vec![
            phone(1, "Galaxy S25", NOW),
            phone(2, "Pixel 9", NOW - 2 * HOUR),
        ],
        there: [(Key([1; 32]), there)].into(),
        ..State::default()
    }
}

#[test]
fn without_a_phone_the_panel_shows_a_code_at_once_which_is_worth_nothing_once_it_closes() {
    let mut app = started(State {
        code: code("618code:one"),
        trouble: Some("There is no network.".into()),
        ..State::default()
    });
    app.press("label:Pair a phone").unwrap();
    app.wait_for("label:The code to scan").unwrap();
    app.wait_for("text:There is no network.").unwrap();
    app.wait_for("text:Scan it with 618code on your phone.")
        .unwrap();
    app.press("label:Copy the code").unwrap();
    app.wait_for("text:Copied").unwrap();
    assert_eq!(app.screen().clipboard(), Some("618code:one"));

    app.press("label:Pair a phone").unwrap();
    gone(&mut app, "label:The code to scan");
    // Another is made as it opens again, from the File menu too.
    app.press("label:File").unwrap();
    app.press("role:menuitem >> text:Phone").unwrap();
    app.wait_for("text:Making a code\u{2026}").unwrap();
}

#[test]
fn the_panel_is_in_the_window_where_the_screen_has_room_over_it() {
    let mut app = started(State {
        code: code("618code:one"),
        ..State::default()
    });
    on_a_large_screen(&app);
    app.press("label:Pair a phone").unwrap();
    app.wait_for("label:The code to scan").unwrap();
    let cell = bounds(&app, "label:Pair a phone");
    let code = bounds(&app, "label:The code to scan");
    assert!(code.origin.y >= cell.bottom(), "{code:?} under {cell:?}");
    assert!(code.bottom() <= WINDOW.height && code.right() <= WINDOW.width);
}

#[test]
fn a_phone_that_came_in_is_told_for_a_moment() {
    let mut app = started(State {
        code: Shown::Taken("Galaxy S25".into()),
        ..State::default()
    });
    app.press("label:Pair a phone").unwrap();
    app.wait_for("text:Galaxy S25 is paired").unwrap();
    seconds(&mut app, 4);
    gone(&mut app, "text:Galaxy S25 is paired");
}

#[test]
fn phones_are_listed_with_how_they_are_and_removed_with_a_second_press() {
    let mut app = started(two());
    app.press("label:Galaxy S25 is connected").unwrap();
    app.wait_for("text:Direct, 23 ms").unwrap();
    app.wait_for("text:Last seen 2h ago").unwrap();
    assert!(!app.shows("Making a code\u{2026}"));

    app.press("label:Pair another").unwrap();
    app.wait_for("text:Making a code\u{2026}").unwrap();
    app.press("label:Hide the code").unwrap();
    gone(&mut app, "text:Making a code\u{2026}");

    // Not meant: nobody presses again.
    app.press("label:Remove Galaxy S25").unwrap();
    app.wait_for("text:Remove?").unwrap();
    seconds(&mut app, 5);
    gone(&mut app, "text:Remove?");
    assert!(app.shows("Galaxy S25"));

    app.press("label:Remove Galaxy S25").unwrap();
    app.press("label:Remove Galaxy S25?").unwrap();
    gone(&mut app, "text:Galaxy S25");
    app.wait_for("label:No phone is connected").unwrap();
    assert!(app.shows("Pixel 9"));

    // The last one leaves room for the next.
    app.press("label:Remove Pixel 9").unwrap();
    app.press("label:Remove Pixel 9?").unwrap();
    app.wait_for("text:Making a code\u{2026}").unwrap();
}

#[test]
fn no_code_is_made_while_phones_may_not_come_in() {
    let mut app = started(State::default());
    app.press("label:Pair a phone").unwrap();
    app.wait_for("text:Making a code\u{2026}").unwrap();
    app.press("label:Off >> nth=0").unwrap();
    gone(&mut app, "text:Making a code\u{2026}");
    app.wait_for("text:Turn phone access on to pair a phone.")
        .unwrap();
    app.press("label:On >> nth=0").unwrap();
    app.wait_for("text:Making a code\u{2026}").unwrap();
}

#[test]
fn the_page_takes_the_address_of_a_relay_or_none() {
    let mut app = started(two());
    app.press("label:Galaxy S25 is connected").unwrap();
    app.press("label:All settings").unwrap();
    app.wait_for("text:/^Last seen 2h ago \u{b7} Paired /")
        .unwrap();
    app.type_text("label:Relay", "relay").unwrap();
    app.press("label:Use it").unwrap();
    app.wait_for("text:/^It needs an address/").unwrap();
    app.clear("label:Relay").unwrap();
    app.type_text("label:Relay", " https://relay.example.com ")
        .unwrap();
    app.press("label:Use it").unwrap();
    gone(&mut app, "text:/^It needs an address/");
    gone(&mut app, "label:Use it");
    let typed = |app: &Headless| {
        let typed = app.screen().input_text("label:Relay").unwrap();
        typed.map(str::to_owned)
    };
    assert_eq!(typed(&app).as_deref(), Some("https://relay.example.com"));
    app.clear("label:Relay").unwrap();
    app.press("label:Use it").unwrap();
    gone(&mut app, "label:Use it");
}
