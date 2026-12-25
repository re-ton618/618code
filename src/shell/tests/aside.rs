//! Threads that are put out of the way in the sidebar, and come back.

use std::sync::Arc;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

use super::agents::{AUDIO, app, chunk, send};
use super::clock::{BEGAN, HOUR, set};
use super::{bounds, count, gone, seconds, start_on};
use crate::storage::WORK_KEY;
use crate::testing::Fake;

const CHART: &str = "Chart axis";

fn choose(app: &mut Headless, title: &str, item: &str) {
    app.right_click(&format!("label:{title}")).unwrap();
    app.press(&format!("text:{item}")).unwrap();
}

/// Its row among the threads of a folder.
fn row(title: &str) -> String {
    format!("label:{title}")
}

#[test]
fn a_settled_thread_goes_to_the_end_of_the_sidebar_and_is_taken_back() {
    let (mut app, _) = app(false);
    choose(&mut app, "Fix login", "Settle");
    gone(&mut app, "role:tab >> text:Fix login");
    gone(&mut app, &row("Fix login"));
    app.wait_for("text:2 running").unwrap();
    app.press("label:Expand Settled").unwrap();
    // To open it leaves it there.
    app.press("label:Open Fix login").unwrap();
    app.wait_for("role:tab >> text:Fix login").unwrap();
    app.wait_for("text:settled just now \u{b7} harbor").unwrap();
    app.press("label:Bring back").unwrap();
    app.wait_for(&row("Fix login")).unwrap();
    gone(&mut app, "label:Collapse Settled");
    app.wait_for("text:3 running").unwrap();
}

/// The cell called `label` in the row of `title`: the one under its time.
fn cell_of(app: &Headless, title: &str, label: &str) -> Option<usize> {
    let row = bounds(app, &row(title));
    let cells = 0..count(app, &format!("label:{label}"));
    cells.into_iter().find(|at| {
        let cell = bounds(app, &format!("label:{label} >> nth={at}"));
        row.contains(&cell.center())
    })
}

#[test]
fn a_finished_thread_is_settled_or_archived_from_its_row_and_nothing_opens() {
    let (mut app, _) = app(false);
    let blinks = "Cover art blinks during a scan";
    let tabs = count(&app, "role:tab");
    for (title, label, shelf) in [
        (CHART, "Settle", "Settled"),
        (blinks, "Archive", "Archived"),
    ] {
        let at = cell_of(&app, title, label).expect("it is offered");
        app.press(&format!("label:{label} >> nth={at}")).unwrap();
        gone(&mut app, &row(title));
        app.wait_for(&format!("label:Expand {shelf}")).unwrap();
    }
    assert_eq!(count(&app, "role:tab"), tabs);
    assert_eq!(count(&app, &format!("role:tab >> text:{blinks}")), 0);
}

#[test]
fn a_thread_at_rest_has_no_mark_and_is_put_away_from_its_row_once_pointed_at() {
    let (mut app, _) = app(false);
    let marks = |app: &Headless, title: &str| count(app, &format!("{} >> role:image", row(title)));
    assert_eq!(marks(&app, AUDIO), 0);
    assert_eq!(marks(&app, CHART), 0);
    assert_eq!(marks(&app, "Fix login"), 1);

    let title = |app: &Headless| bounds(app, &format!("{} >> text:{AUDIO}", row(AUDIO)));
    let before = title(&app);
    assert_eq!(cell_of(&app, AUDIO, "Settle"), None);
    app.hover(&row(AUDIO)).unwrap();
    assert!(cell_of(&app, AUDIO, "Settle").is_some());
    assert!(cell_of(&app, AUDIO, "Archive").is_some());
    assert_eq!(title(&app), before);
    // One in a turn is not put away by a slip.
    app.hover(&row("Fix login")).unwrap();
    assert_eq!(cell_of(&app, "Fix login", "Settle"), None);
    assert_eq!(cell_of(&app, AUDIO, "Settle"), None);
}

#[test]
fn a_snoozed_thread_comes_back_as_its_time_passes() {
    let (mut app, _) = app(false);
    app.right_click(&row(CHART)).unwrap();
    app.press("text:Snooze").unwrap();
    app.press("text:/^An hour/").unwrap();
    gone(&mut app, &row(CHART));
    app.wait_for("label:Expand Snoozed").unwrap();
    seconds(&mut app, 59 * 60);
    assert_eq!(count(&app, &row(CHART)), 0);
    seconds(&mut app, 61);
    app.wait_for(&row(CHART)).unwrap();
    gone(&mut app, "label:Expand Snoozed");
}

#[test]
fn a_snooze_goes_by_the_systems_clock_and_ends_without_a_window() {
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), Arc::<Fake>::default(), false);
    app.right_click(&row(CHART)).unwrap();
    app.press("text:Snooze").unwrap();
    app.press("text:/^An hour/").unwrap();
    app.press("label:Expand Snoozed").unwrap();
    app.wait_for("text:/^until .* lattice$/").unwrap();
    let until = |app: &Headless| {
        let texts = app.screen().texts().into_iter();
        let mut until = texts.filter(|text| text.starts_with("until "));
        until.next().map(str::to_owned)
    };
    let picked = until(&app);
    // Set back, it is the same time of day, and longer until then.
    set(&mut app, BEGAN - HOUR / 2);
    seconds(&mut app, 2);
    assert_eq!(until(&app), picked);
    app.press_window_close("main").unwrap();
    assert!(app.window_ids().unwrap().is_empty());
    let is_snoozed = || storage.entries()[WORK_KEY].contains("snoozed");
    seconds(&mut app, HOUR + 60);
    assert!(is_snoozed());
    seconds(&mut app, HOUR / 2);
    assert!(!is_snoozed());
    app.reopen().unwrap();
    app.wait_for(&row(CHART)).unwrap();
}

#[test]
fn a_time_of_the_users_own_is_picked_in_a_panel() {
    let (mut app, _) = app(false);
    app.right_click(&row(CHART)).unwrap();
    app.press("text:Snooze").unwrap();
    app.press("text:Pick a time\u{2026}").unwrap();
    app.wait_for("text:Back tomorrow, 09:00").unwrap();
    app.press("label:Next month").unwrap();
    // The tests' clock begins in January 2027.
    app.press("label:2027-02-19").unwrap();
    app.wait_for("text:Back Fri 19 Feb, 09:00").unwrap();
    app.press("label:Snooze").unwrap();
    gone(&mut app, "label:2027-02-19");
    app.press("label:Expand Snoozed").unwrap();
    app.wait_for("text:until Fri 19 Feb, 09:00 \u{b7} lattice")
        .unwrap();
}

#[test]
fn an_archived_thread_is_restored_in_the_next_run() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    send(&mut app, &fake, AUDIO, "Go on");
    fake.says(chunk("Here."));
    app.wait_for("text:Here.").unwrap();
    choose(&mut app, AUDIO, "Archive");
    app.wait_for("label:Expand Archived").unwrap();
    seconds(&mut app, 1);
    drop(app);
    let mut app = start_on(storage.clone(), fake.clone(), true);
    app.press("label:Expand Archived").unwrap();
    app.press("label:Restore").unwrap();
    app.wait_for(&row(AUDIO)).unwrap();
    gone(&mut app, "label:Collapse Archived");
    assert_eq!(count(&app, &format!("role:tab >> text:{AUDIO}")), 0);
    app.press(&row(AUDIO)).unwrap();
    app.wait_for("text:/^Opening the conversation/").unwrap();
    assert!(fake.args().ends_with("--session-id s-1"));
    seconds(&mut app, 1);
    assert!(!storage.entries()[WORK_KEY].contains(r#""archived":true"#));
}

#[test]
fn an_unsent_message_is_marked_once_its_thread_is_left() {
    let (mut app, _) = app(false);
    // One of the test world has a draft.
    let marks = |app: &Headless| count(app, "label:Unsent message");
    app.wait_for("label:Unsent message").unwrap();
    assert_eq!(marks(&app), 1);
    app.type_text("label:Message", "Half a").unwrap();
    assert_eq!(marks(&app), 1);
    app.press("role:tab >> text:Agents").unwrap();
    seconds(&mut app, 1);
    assert_eq!(marks(&app), 2);
}

fn asks(fake: &Fake) {
    fake.says(json!({
        "type": "extension_ui_request", "id": "r1", "method": "select", "approval": true,
        "title": "Allow tool: bash\nCommand: make all",
        "options": ["Approve", "Approve bash for this session", "Deny"],
    }));
}

const STAYS: &str = "text:It needs you now, so it stays.";

#[test]
fn one_that_asks_while_it_is_put_away_stays_and_the_menu_says_so() {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Go on");
    app.right_click(&row(AUDIO)).unwrap();
    app.wait_for("text:Settle").unwrap();
    assert_eq!(count(&app, STAYS), 0);
    asks(&fake);
    app.wait_for(STAYS).unwrap();
    app.press("text:Settle").unwrap();
    gone(&mut app, STAYS);
    app.wait_for("text:3 waiting").unwrap();
    assert_eq!(count(&app, "label:Expand Settled"), 0);

    // As it was seen to ask it goes, and the shelf tells that it waits.
    choose(&mut app, AUDIO, "Settle");
    app.wait_for("label:Expand Settled >> text:1 waiting")
        .unwrap();
    app.wait_for("text:2 waiting").unwrap();
}

#[test]
fn one_that_asks_while_its_time_is_picked_stays_and_the_panel_says_so() {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Go on");
    app.right_click(&row(AUDIO)).unwrap();
    app.press("text:Snooze").unwrap();
    app.press("text:Pick a time\u{2026}").unwrap();
    app.wait_for("text:Back tomorrow, 09:00").unwrap();
    asks(&fake);
    app.wait_for(STAYS).unwrap();
    app.press("label:Snooze").unwrap();
    seconds(&mut app, 1);
    assert_eq!(count(&app, STAYS), 1);
    app.press("label:Cancel").unwrap();
    gone(&mut app, STAYS);
    assert_eq!(count(&app, "label:Expand Snoozed"), 0);
}

#[test]
fn a_folder_that_looks_empty_says_why_it_cannot_be_removed() {
    let (mut app, _) = app(false);
    let titles = ["Merge notes edited offline", "Release notes for 2.4"];
    let menu = |app: &mut Headless| {
        app.right_click("label:Collapse fieldnotes").unwrap();
        app.wait_for("text:Add a folder\u{2026}").unwrap();
    };
    let why = "text:It has settled or snoozed threads, so it stays.";
    for title in titles {
        choose(&mut app, title, "Settle");
        gone(&mut app, &row(title));
    }
    menu(&mut app);
    app.wait_for(why).unwrap();
    assert_eq!(count(&app, "text:/^Remove this folder/"), 0);
    app.press_key("escape").unwrap();
    gone(&mut app, why);
    app.press("label:Expand Settled").unwrap();
    for title in titles {
        choose(&mut app, &format!("Open {title}"), "Archive");
        gone(&mut app, &format!("label:Open {title}"));
    }
    menu(&mut app);
    app.wait_for("text:Remove this folder and 2 archived threads")
        .unwrap();
}
