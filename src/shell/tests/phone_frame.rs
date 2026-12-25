//! The phone's frame: the list, a thread that begins, the settings, the
//! pairing, and the ways back.

use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_testing::Headless;

use super::on_a_phone::phone;
use super::{bounds, count, gone, seconds};
use crate::model::Model;
use crate::model::computer::{Line, Pairing, State};
use crate::remote::link::Way;
use crate::remote::pairing::{Code, Computer, Key, Place, Secret};

const LOGIN: &str = "Fix login";
const CHART: &str = "Chart axis";
const AUDIO: &str = "Gapless playback of Opus";

fn paired(line: Line) -> State {
    let mut state = State::default();
    state.paired = Some(Computer {
        key: Key([1; 32]),
        name: "tower".to_owned(),
        place: Place::default(),
    });
    state.line = line;
    state.version = "0.1.0".into();
    state
}

fn there(model: &mut Model) {
    model.computer = Some(paired(Line::There(Way {
        direct: true,
        takes: 23,
        sent: 1_500_000,
        came: 34_200,
    })));
}

fn list(change: fn(&mut Model)) -> Headless {
    let mut app = phone("agents", Arc::default(), change);
    app.wait_for("label:Search threads").unwrap();
    app
}

fn row(title: &str) -> String {
    format!("label:{title}")
}

#[test]
fn the_list_has_who_waits_first_and_answers_it_in_place() {
    let mut app = list(there);
    app.wait_for("text:tower").unwrap();
    app.wait_for("text:3 running").unwrap();
    app.wait_for("text:2 waiting").unwrap();
    let top = |app: &Headless, selector: &str| bounds(app, selector).origin.y.0;
    let asks = top(&app, &format!("label:Open {AUDIO}"));
    let answer = top(&app, "label:Allow once");
    let folder = top(&app, "label:Collapse harbor");
    assert!(asks < answer && answer < folder);
    // In a folder too, who works comes after who waits.
    let limits = top(&app, &row("Rate limit the token endpoint"));
    assert!(folder < limits && limits < top(&app, &row(LOGIN)));

    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
    gone(&mut app, &format!("label:Open {AUDIO}"));
    app.wait_for("text:4 running").unwrap();
    // It was answered from the list, which still shows.
    assert_eq!(count(&app, "label:Message"), 0);
}

#[test]
fn the_search_leaves_what_it_finds_and_back_brings_all_again() {
    let mut app = list(there);
    app.press("label:Search threads").unwrap();
    app.type_text("label:Search threads", "axis").unwrap();
    gone(&mut app, &row(LOGIN));
    app.wait_for(&row(CHART)).unwrap();
    app.type_text("label:Search threads", "nothing is called this")
        .unwrap();
    app.wait_for("text:No threads found.").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    app.wait_for("text:tower").unwrap();
}

#[test]
fn a_thread_begins_in_the_folder_it_is_begun_in_and_goes_unless_something_is_said() {
    let mut app = list(there);
    let before = count(&app, "label:New thread here");
    app.press("label:New thread here >> nth=1").unwrap();
    app.wait_for("label:Folder: 618player").unwrap();
    app.wait_for("label:Agent: Claude").unwrap();
    app.press("label:Folder: 618player").unwrap();
    app.press("label:lattice").unwrap();
    app.wait_for("label:Folder: lattice").unwrap();
    app.press("label:Agent: Claude").unwrap();
    app.press("label:Google").unwrap();
    app.wait_for("label:Model: Gemini Flash").unwrap();
    app.press("label:Back").unwrap();
    app.wait_for("text:tower").unwrap();
    assert_eq!(count(&app, "label:New thread here"), before);
    assert_eq!(count(&app, "label:New thread"), 1);

    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up the logs").unwrap();
    app.press("label:Send").unwrap();
    gone(&mut app, "label:Agent: Claude");
    app.back().unwrap();
    app.wait_for(&row("Tidy up the logs")).unwrap();
}

#[test]
fn back_closes_what_is_open_then_the_page_and_ends_at_the_list() {
    let mut app = list(there);
    app.press("label:Settings").unwrap();
    app.wait_for("text:Direct, 23 ms").unwrap();
    app.wait_for("text:1.5 MB sent, 34.2 KB received").unwrap();
    app.press("label:Theme: Dark Modern").unwrap();
    app.wait_for("label:Light Modern").unwrap();
    app.back().unwrap();
    gone(&mut app, "label:Light Modern");
    app.wait_for("text:Direct, 23 ms").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    // There it is Home's to do, and the app stays as it is.
    app.back().unwrap();
    seconds(&mut app, 1);
    app.wait_for(&row(LOGIN)).unwrap();
}

#[test]
fn a_long_press_opens_the_menu_and_not_the_thread() {
    let mut app = list(there);
    app.long_press(&format!("text:{LOGIN}")).unwrap();
    app.press("label:Snooze").unwrap();
    app.press("text:/^Tomorrow/").unwrap();
    gone(&mut app, &row(LOGIN));
    app.press("label:Expand Snoozed \u{b7} 1").unwrap();
    app.press("label:Bring back").unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    assert_eq!(count(&app, "label:Message"), 0);
}

#[test]
fn the_computer_is_told_of_while_it_is_not_there_and_is_forgotten_by_a_second_press() {
    let mut app = list(|model| {
        let why = "The network has no way to it.".into();
        model.computer = Some(paired(Line::Away { since: 0, why }));
    });
    app.wait_for("text:/^Offline since/").unwrap();
    app.wait_for("text:/^tower is not there: The network has no way to it\\. /")
        .unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Forget this computer\u{2026}").unwrap();
    app.wait_for("label:Forget tower").unwrap();
    app.press("label:Keep it").unwrap();
    gone(&mut app, "label:Forget tower");
}

#[test]
fn a_phone_that_knows_no_computer_says_how_to_pair_and_why_it_did_not() {
    let mut app = phone("agents", Arc::default(), |model| {
        let mut state = State::default();
        state.pairing = Pairing::Failed("The code is too old.".into());
        model.computer = Some(state);
    });
    app.wait_for("text:The code is too old.").unwrap();
    assert_eq!(count(&app, "label:Pair"), 0);
    app.type_text("label:Code", "618").unwrap();
    app.wait_for("label:Pair").unwrap();
    app.back().unwrap();
    app.wait_for("label:Code").unwrap();
}

#[test]
fn a_link_shows_whose_computer_it_is_of_and_what_goes_before_anything_is_done() {
    let mut app = phone("agents", Arc::default(), |model| {
        there(model);
        let computer = Computer {
            key: Key([2; 32]),
            name: "elsewhere".to_owned(),
            place: Place::default(),
        };
        let secret = Secret([1; 16]);
        let code = Box::new(Code { computer, secret });
        model.computer.as_mut().unwrap().pairing = Pairing::Asked(code);
    });
    app.wait_for("text:/pair with \u{201c}elsewhere\u{201d}/")
        .unwrap();
    app.wait_for("text:/^This phone would leave tower\\./")
        .unwrap();
    assert_eq!(count(&app, &row(LOGIN)), 0);
    app.wait_for("label:Pair with elsewhere").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    app.wait_for("text:tower").unwrap();
}

#[test]
fn nothing_is_under_the_keyboard_or_the_systems_bars_however_large_the_text() {
    let mut app = list(there);
    app.set_environment("a phone", |environment| {
        environment.safe_area.top = px(30.0);
        environment.safe_area.bottom = px(24.0);
        environment.font_scale = 2.0;
    })
    .unwrap();
    let ends = |app: &Headless, selector: &str| {
        let of = bounds(app, selector);
        (of.origin.y + of.size.height).0
    };
    assert_eq!(bounds(&app, "label:Settings").origin.y.0, 30.0);
    assert_eq!(ends(&app, "label:New thread"), 915.0 - 24.0);
    // A row grows with what it says.
    let time = format!("{} >> text:Working", row(LOGIN));
    assert!(ends(&app, &time) < ends(&app, &row(LOGIN)));
    assert!(bounds(&app, &row(LOGIN)).size.height.0 > 62.0);
    app.press("label:New thread").unwrap();
    app.wait_for("label:Message").unwrap();
    app.set_environment("the keyboard", |environment| {
        environment.keyboard_height = px(320.0);
    })
    .unwrap();
    assert!(ends(&app, "label:Message") <= 915.0 - 320.0);
}
