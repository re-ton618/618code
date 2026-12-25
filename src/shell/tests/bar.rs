//! The bar under the workspace, as the user arranged it.

use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::agents::{AUDIO, send};
use super::folder::app_in;
use super::run::{RUN, STOP, given};
use super::subagents::lifecycle;
use super::voice::listen;
use super::{bounds, count, gone, seconds, start_on};
use crate::storage::SETTINGS_KEY;
use crate::terminals::Foreground;
use crate::testing::{Fake, Folder};

const OF_THE_BAR: &str = "label:Bottom bar";
const ALL: [&str; 12] = [
    "counts",
    "thread",
    "folder",
    "editor",
    "terminals",
    "run",
    "subagents",
    "at-work",
    "microphone",
    "changes",
    "context",
    "usage",
];

/// The cells of an item, by what they are called; the other one of the run
/// button is there where the folder has a command.
fn cells(slug: &str) -> &'static [&'static str] {
    match slug {
        "counts" => &["Active threads"],
        "thread" => &["Switch thread"],
        "folder" => &["Folder"],
        "editor" => &["Open in editor", "Open in another editor"],
        "terminals" => &["Terminals"],
        "run" => &["Give a command to run"],
        "subagents" => &["Subagents"],
        "at-work" => &["Agents at work"],
        "microphone" => &["Listening elsewhere"],
        "changes" => &["Changed lines"],
        "context" => &["Context"],
        "usage" => &["Usage limits"],
        _ => unreachable!("{slug} is no item"),
    }
}

fn kept(order: &[&str], hidden: &[&str]) -> Arc<MemoryStorage> {
    let settings = json!({ "volume": 20, "bar": { "order": order, "hidden": hidden } });
    MemoryStorage::new([(SETTINGS_KEY.to_owned(), settings.to_string())])
}

fn started(storage: &Arc<MemoryStorage>) -> (Headless, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    let app = start_on(storage.clone(), fake.clone(), false);
    (app, fake)
}

fn tiled(app: &mut Headless, width: f32) {
    app.set_viewport(size(px(width), px(900.0))).unwrap();
    seconds(app, 1);
}

fn cell(name: &str) -> String {
    format!("{OF_THE_BAR} >> label:{name} >> nth=0")
}

fn shows(app: &Headless, name: &str) -> bool {
    count(app, &format!("{OF_THE_BAR} >> label:{name}")) > 0
}

/// The cells there are, in the order of the window, where each begins and
/// ends.
fn laid_out(app: &Headless, order: &[&str]) -> Vec<(&'static str, f32, f32)> {
    let names = order.iter().flat_map(|slug| cells(slug));
    let there = names.filter(|name| shows(app, name));
    there
        .map(|name| {
            let of = bounds(app, &cell(name));
            (*name, of.origin.x.0, of.origin.x.0 + of.size.width.0)
        })
        .collect()
}

/// The agent changes some lines of a file.
fn change(fake: &Fake) {
    fake.says(json!({
        "type": "tool_execution_start", "toolCallId": "a", "toolName": "edit",
        "args": { "path": "a.rs" },
    }));
    fake.says(json!({
        "type": "tool_execution_end", "toolCallId": "a", "toolName": "edit",
        "result": { "details": { "diff": "+1|one\n-2|two" } },
    }));
}

/// Shuffles by a rule of its own, so that a set that fails does so again.
fn shuffled(seed: &mut u32) -> Vec<&'static str> {
    let mut next = |below: usize| {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 16) as usize % below
    };
    let mut order = ALL.to_vec();
    for at in (1..order.len()).rev() {
        order.swap(at, next(at + 1));
    }
    order
}

#[test]
fn in_any_order_and_with_any_set_the_cells_follow_each_other_within_the_bar() {
    let mut seed = 618;
    let mut seen = Vec::new();
    for round in 0..14 {
        let order = shuffled(&mut seed);
        // All of them at first, then fewer and fewer.
        let hidden = &shuffled(&mut seed)[..round / 2];
        let (mut app, fake) = started(&kept(&order, hidden));
        send(&mut app, &fake, AUDIO, "Hand it on");
        fake.says(lifecycle("Reader", "started"));
        change(&fake);
        listen(&mut app, &fake);
        app.press("role:tab >> text:Agents").unwrap();
        app.wait_for(&cell("Listening elsewhere")).unwrap();
        for width in [560.0, 700.0, 960.0, 1440.0] {
            tiled(&mut app, width);
            let all = laid_out(&app, &order);
            let says = || format!("{width} {order:?} without {hidden:?}: {all:?}");
            seen.extend(all.iter().map(|of| of.0));
            let bar = bounds(&app, OF_THE_BAR);
            let (mut at, end) = (bar.origin.x.0, bar.origin.x.0 + bar.size.width.0);
            for &(name, from, to) in &all {
                assert!(from >= at - 0.01, "{name} at {}", says());
                assert!(to - from >= 23.0, "{name} at {}", says());
                at = to;
            }
            assert!(at <= end + 0.01, "{}", says());
            assert!(shows(&app, "Listening elsewhere"), "{}", says());
            for slug in hidden.iter().filter(|slug| **slug != "microphone") {
                for name in cells(slug) {
                    assert!(!shows(&app, name), "{name} at {}", says());
                }
            }
        }
    }
    for name in ALL.iter().flat_map(|slug| cells(slug)) {
        assert!(seen.contains(name), "{name} is in none of them");
    }
}

fn arranged(storage: &MemoryStorage) -> Value {
    let settings: Value = serde_json::from_str(&storage.entries()[SETTINGS_KEY]).unwrap();
    settings["bar"].clone()
}

#[test]
fn settings_hides_moves_and_puts_back_and_it_is_kept() {
    let storage = MemoryStorage::new(None);
    let (mut app, _) = started(&storage);
    tiled(&mut app, 1440.0);
    let at_first = laid_out(&app, &ALL);
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.press("label:Hide: Folder and branch").unwrap();
    gone(&mut app, &cell("Folder"));
    app.press("label:Move earlier: Usage limits").unwrap();
    seconds(&mut app, 1);
    let usage_first = |app: &Headless| {
        let (usage, context) = (cell("Usage limits"), cell("Context"));
        bounds(app, &usage).origin.x < bounds(app, &context).origin.x
    };
    assert!(usage_first(&app));
    // The one of the microphone has no way to be hidden, and says why.
    assert_eq!(count(&app, "label:/^(Hide|Show): Microphone/"), 0);
    app.wait_for("label:/^It cannot be hidden/").unwrap();
    assert_eq!(arranged(&storage)["hidden"], json!(["folder"]));
    drop(app);

    let (mut app, _) = started(&storage);
    tiled(&mut app, 1440.0);
    assert!(usage_first(&app) && !shows(&app, "Folder"));
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.press("label:Reset the bottom bar").unwrap();
    app.wait_for(&cell("Folder")).unwrap();
    app.press("role:tab >> text:Fix login").unwrap();
    seconds(&mut app, 1);
    assert_eq!(laid_out(&app, &ALL), at_first);
    assert_eq!(arranged(&storage)["hidden"], json!([]));
}

#[test]
fn hidden_limits_are_not_asked_for_until_they_are_shown() {
    let storage = kept(&[], &["usage"]);
    let (mut app, fake) = started(&storage);
    let asked = |fake: &Fake| {
        let ran = fake.ran.lock().unwrap();
        ran.iter().any(|(args, _)| args == "usage --json")
    };
    // A thread that counts against one runs all the time.
    seconds(&mut app, 20 * 60);
    assert!(!asked(&fake));
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.press("label:Show: Usage limits").unwrap();
    app.wait_until("they are asked for", super::SOON, |_| asked(&fake))
        .unwrap();
}

#[test]
fn a_thread_at_work_has_its_title_where_the_bar_has_it_nowhere_else() {
    let title = "label:Agents at work >> text:Fix login";
    let (app, _) = started(&MemoryStorage::new(None));
    assert_eq!(count(&app, title), 0);
    let (app, _) = started(&kept(&[], &["thread"]));
    assert_eq!(count(&app, title), 1);
}

#[test]
fn an_open_microphone_is_told_of_under_a_terminal_in_a_window_of_any_height() {
    let (mut app, fake) = started(&MemoryStorage::new(None));
    send(&mut app, &fake, AUDIO, "Go on");
    listen(&mut app, &fake);
    let microphone = cell("Listening elsewhere");
    assert!(!shows(&app, "Listening elsewhere"));
    // The message box is in the tab in front, and the terminal over that.
    app.press_key("ctrl+`").unwrap();
    app.wait_for(&microphone).unwrap();
    let windows = [
        (560.0, 360.0),
        (700.0, 450.0),
        (1280.0, 500.0),
        (700.0, 900.0),
    ];
    for (width, height) in windows {
        app.set_viewport(size(px(width), px(height))).unwrap();
        seconds(&mut app, 1);
        let panel = bounds(&app, "label:Terminal >> nth=0");
        let (top, tall) = (panel.origin.y.0, panel.size.height.0);
        assert!(top >= 8.0 && tall >= 290.0, "{width}x{height}: {panel:?}");
        let bar = bounds(&app, OF_THE_BAR).origin.y.0;
        assert!(top + tall + 8.0 <= bar, "{width}x{height}: {panel:?}");
        let cell = bounds(&app, &microphone);
        assert!(cell.origin.y.0 >= bar, "{width}x{height}: {cell:?}");
        assert!(cell.origin.x.0 + cell.size.width.0 <= width - 8.0);
    }
    app.press_key("ctrl+`").unwrap();
    gone(&mut app, &microphone);
}

#[test]
fn over_the_bar_a_press_hides_the_terminal_and_does_nothing_else_but_at_the_microphone() {
    let (mut app, fake) = started(&MemoryStorage::new(None));
    let hides = "label:Hide the terminal";
    let shown = |app: &mut Headless| {
        app.press_key("ctrl+`").unwrap();
        app.wait_for(hides).unwrap();
        seconds(app, 1);
        // The bar is not under what dims the rest.
        let dimmed = bounds(app, hides);
        let bar = bounds(app, OF_THE_BAR).origin.y.0;
        assert!(dimmed.origin.y.0 + dimmed.size.height.0 <= bar);
    };
    let over = "label:Over the bar";
    shown(&mut app);
    // All of the bar inside its line.
    let (cover, bar) = (bounds(&app, over), bounds(&app, OF_THE_BAR));
    assert_eq!(cover.size.width.0 + 2.0, bar.size.width.0);
    assert_eq!(cover.size.height.0 + 2.0, bar.size.height.0);
    app.press(over).unwrap();
    gone(&mut app, hides);
    gone(&mut app, over);

    send(&mut app, &fake, AUDIO, "Go on");
    listen(&mut app, &fake);
    shown(&mut app);
    // It shows the thread that is spoken to, which the terminal was over.
    app.press(&cell("Listening elsewhere")).unwrap();
    gone(&mut app, hides);
    assert!(!shows(&app, "Listening elsewhere"));
    app.press("label:Flaky checkout test >> nth=0").unwrap();
    app.wait_for(&cell("Listening elsewhere")).unwrap();
    shown(&mut app);
    app.press(&cell("Listening elsewhere")).unwrap();
    app.wait_for("label:Stop listening").unwrap();
}

#[test]
fn hiding_items_makes_room_for_the_changed_lines_in_half_a_screen() {
    let shown = |hidden: &[&str]| {
        let (mut app, fake) = started(&kept(&[], hidden));
        tiled(&mut app, 1440.0);
        send(&mut app, &fake, AUDIO, "Change it");
        change(&fake);
        app.wait_for(&cell("Changed lines")).unwrap();
        tiled(&mut app, 700.0);
        shows(&app, "Changed lines")
    };
    assert!(!shown(&[]));
    assert!(shown(&["thread", "folder", "editor"]));
}

#[test]
fn the_terminals_tell_of_a_run_whose_button_is_hidden() {
    let (mut app, fake) = given(&MemoryStorage::new(None));
    app.press(RUN).unwrap();
    app.wait_for(STOP).unwrap();
    let runs = Foreground::Program(Some("cargo run".to_owned()));
    *fake.shell(0).foreground.lock().unwrap() = runs;
    seconds(&mut app, 3);
    app.hover(&cell("Terminals")).unwrap();
    app.wait_for("text:/^Show the terminal of/").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.press("label:Hide: Run").unwrap();
    gone(&mut app, STOP);
    app.hover(&cell("Terminals")).unwrap();
    app.wait_for("text:cargo run \u{b7} harbor").unwrap();
}

#[test]
fn an_editor_that_does_not_start_is_told_of_at_the_file_too() {
    let folder = Folder::new("editor", &[("a.txt", "one\n")]);
    let (mut app, _) = app_in(&folder);
    tiled(&mut app, 1440.0);
    app.press("label:Open in another editor").unwrap();
    app.press("text:VS Code").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.press("label:Hide: Open in editor").unwrap();
    gone(&mut app, &cell("Open in editor"));
    app.press("label:Show files and changes").unwrap();
    app.wait_for("label:a.txt").unwrap();
    app.press("label:a.txt").unwrap();
    app.wait_for("label:Open file in editor").unwrap();
    app.press("label:Open file in editor").unwrap();
    seconds(&mut app, 1);
    app.hover("label:Open file in editor").unwrap();
    app.wait_for("text:VS Code did not start.").unwrap();
}

#[test]
fn why_a_terminal_did_not_start_is_told_though_its_cell_is_hidden() {
    let (mut app, fake) = started(&kept(&[], &["terminals"]));
    assert!(!shows(&app, "Terminals"));
    // The key works without it.
    app.press_key("ctrl+`").unwrap();
    app.wait_for("label:Hide the terminal").unwrap();
    seconds(&mut app, 1);
    let shell = fake.shell(0);
    shell.output.put(b"no such file: rc\r\n");
    shell.output.end(1);
    app.wait_for(&cell("Terminals")).unwrap();
    app.press(&cell("Terminals")).unwrap();
    gone(&mut app, &cell("Terminals"));
    app.wait_for("label:Hide the terminal").unwrap();
}
