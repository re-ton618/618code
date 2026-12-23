//! The shell, headless: the app's root on an engine without a window, its
//! time moved by hand. These check what the views show and do; how they
//! look needs a real host (`scripts/headless.sh`).

mod chat;
mod chrome;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use nsh_core::prelude::*;
use nsh_core::{MountItem, NodeId};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_testing::{DragOptions, Headless, MemoryStorage};

use crate::storage::{LAYOUT_KEY, SETTINGS_KEY};

const WINDOW: Size<Points> = Size {
    width: px(1280.0),
    height: px(800.0),
};
const SOON: Duration = Duration::from_secs(2);

fn start(storage: Arc<MemoryStorage>) -> Headless {
    let mut config = EngineConfig::new(Root::of::<crate::App>());
    config.viewport = WINDOW;
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.storage = Some(storage);
    config.clock = Clock::manual(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:File").unwrap();
    app
}

fn fresh() -> Headless {
    start(MemoryStorage::new(None))
}

fn seconds(app: &mut Headless, seconds: u64) {
    app.run_for(Duration::from_secs(seconds)).unwrap();
}

fn gone(app: &mut Headless, selector: &str) {
    app.wait_for_gone(selector, SOON).unwrap();
}

fn count(app: &Headless, selector: &str) -> usize {
    app.screen().count(selector).unwrap()
}

/// Where what `selector` finds is in its window.
fn bounds(app: &Headless, selector: &str) -> Bounds<Points> {
    let layout = app.screen().layout(selector).unwrap();
    layout
        .unwrap_or_else(|| panic!("{selector} is laid out"))
        .bounds
}

/// The tab called `title`, dragged up and out of the window.
fn tear_off(app: &mut Headless, title: &str) {
    let tab = format!("role:tab >> text:{title}");
    let out = point(px(200.0), px(-400.0));
    app.drag(&tab, out, DragOptions::default()).unwrap();
}

/// All that is said on screen.
fn words(app: &Headless) -> usize {
    app.screen().texts().iter().map(|text| text.len()).sum()
}

#[test]
fn a_thread_streams_and_all_of_them_change_the_screen_once_a_frame() {
    let mut app = fresh();
    app.wait_for("role:tab >> text:Fix login").unwrap();
    app.wait_for("text:3 running").unwrap();
    app.wait_for("text:2 waiting").unwrap();
    // The first tick of the agents, and what it brings on screen.
    seconds(&mut app, 1);

    let before = (words(&app), app.work_counts().unwrap().commits);
    seconds(&mut app, 2);
    let after = (words(&app), app.work_counts().unwrap().commits);
    assert_ne!(before.0, after.0);
    // Three threads report some ninety times a second between them.
    let commits = after.1 - before.1;
    assert!(commits <= 2 * 61, "{commits} commits in two seconds");
}

/// The view an item of a batch draws anew.
fn drawn(item: &MountItem) -> Option<NodeId> {
    match item {
        MountItem::Create { id, .. }
        | MountItem::Text { id, .. }
        | MountItem::ViewStyle { id, .. }
        | MountItem::ViewProps { id, .. }
        | MountItem::AccessibilityLabel { id, .. } => Some(*id),
        _ => None,
    }
}

#[test]
fn text_that_streams_in_draws_nothing_but_its_entry() {
    let mut app = fresh();
    // The others rest: what they do is to show in the sidebar.
    app.press("role:tab >> text:Agents").unwrap();
    for _ in 0..5 {
        app.press("label:All threads >> label:Stop >> nth=0")
            .unwrap();
    }
    app.wait_for("text:0 running").unwrap();
    app.press("role:tab >> text:Fix login").unwrap();
    app.type_text("label:Message", "How does this work?")
        .unwrap();
    app.press("label:Send").unwrap();
    app.wait_for_within("text:/The session goes through/", SOON * 10)
        .unwrap();

    let batches: Arc<Mutex<Vec<HashSet<NodeId>>>> = Arc::default();
    let seen = batches.clone();
    app.observe(move |_, batch| {
        let drawn: HashSet<_> = batch.items.iter().filter_map(drawn).collect();
        if !drawn.is_empty() {
            seen.lock().unwrap().push(drawn);
        }
    });
    seconds(&mut app, 1);
    let batches = std::mem::take(&mut *batches.lock().unwrap());
    assert!(app.shows("0 waiting") && app.shows("1 running"));

    // The chat is right of the sidebar, under the tabs and over the bar.
    let (left, top) = {
        let sidebar = bounds(&app, "label:Flaky checkout test");
        let tab = bounds(&app, "role:tab >> text:Fix login");
        (
            sidebar.origin.x.0 + sidebar.size.width.0,
            tab.origin.y.0 + tab.size.height.0,
        )
    };
    // Past the window's end is what a conversation has out of view.
    let bar = bounds(&app, "label:Active threads").origin.y.0..WINDOW.height.0;
    let outside: HashSet<NodeId> = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|node| {
            let at = node.bounds.origin;
            at.x.0 < left || at.y.0 < top || bar.contains(&at.y.0)
        })
        .map(|node| node.id)
        .collect();
    let far = batches
        .iter()
        .filter(|drawn| !drawn.is_disjoint(&outside))
        .count();
    assert!(batches.len() >= 20, "{} batches", batches.len());
    // The times on screen go on, once a second.
    assert!(far <= 2, "{far} of {} batches reach far", batches.len());
    // A chunk is a few views: its paragraph, and what holds it.
    let mut sizes: Vec<_> = batches.iter().map(HashSet::len).collect();
    sizes.sort_unstable();
    let usual = sizes[sizes.len() / 2];
    assert!(usual <= 4, "a chunk draws {usual} views");
}

#[test]
fn a_tab_dragged_out_streams_on_in_its_own_window_and_comes_back() {
    let mut app = fresh();
    app.wait_for("role:tab >> text:Fix login").unwrap();
    tear_off(&mut app, "Fix login");
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);
    seconds(&mut app, 1);

    let before = words(&app);
    seconds(&mut app, 3);
    assert_ne!(before, words(&app));

    app.press_window_close("window-1").unwrap();
    assert_eq!(app.window_ids().unwrap(), ["main"]);
    app.wait_for("role:tab >> text:Fix login").unwrap();
    assert!(!app.quit());
}

#[test]
fn the_windows_of_the_last_run_open_again() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    app.wait_for("role:tab >> text:Fix login").unwrap();
    tear_off(&mut app, "Fix login");
    seconds(&mut app, 1);
    assert!(storage.entries()[LAYOUT_KEY].contains("h(t(thread-1*))"));

    // Closed at the main window, the app goes with all of its windows, and
    // the tabs stay where they are.
    app.press_window_close("main").unwrap();
    assert!(app.quit());
    let mut app = start(storage);
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);
}

#[test]
fn an_approval_waits_in_the_chat_and_is_given_there() {
    let mut app = fresh();
    app.press("role:tab >> text:Gapless playback of Opus")
        .unwrap();
    app.wait_for("label:Allow once").unwrap();
    seconds(&mut app, 60);
    assert!(app.shows("Allow once"));

    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
    app.wait_for("label:/^Ran cargo test audio::decoder/")
        .unwrap();
}

#[test]
fn a_message_goes_out_waits_or_stops_the_turn() {
    let mut app = fresh();
    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up the logs").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("role:tab >> text:Tidy up the logs").unwrap();
    // It runs: what is typed now waits.
    app.wait_for("label:Stop").unwrap();
    app.press("label:Stop").unwrap();
    app.wait_for("text:Stopped").unwrap();
}

#[test]
fn how_the_composer_is_while_it_works_is_kept() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    app.press("label:File").unwrap();
    app.press("text:Always full size").unwrap();
    seconds(&mut app, 1);
    assert!(storage.entries()[SETTINGS_KEY].contains(r#""working_composer":"full""#));
}
