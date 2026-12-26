//! The shell, headless: the app's root on an engine without a window, its
//! time moved by hand. These check what the views show and do; how they
//! look needs a real host (`scripts/headless.sh`).

mod agents;
mod aside;
mod background;
mod bar;
mod beat;
mod calls;
mod capri;
mod chat;
mod chrome;
mod clock;
mod figures;
mod find;
mod folder;
mod hints;
#[cfg(unix)]
mod kept;
mod keyboard;
mod line;
mod links;
mod message;
mod news;
mod on_a_phone;
mod phone;
mod phone_frame;
mod pi;
mod pictures;
mod run;
mod skills_page;
mod subagents;
mod terminals;
mod trust;
mod turns;
mod updates;
mod usage;
mod voice;
mod voice_page;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig};
use nsh_testing::{DragOptions, Headless, MemoryStorage};

use crate::storage::{LAYOUT_KEY, SETTINGS_KEY};
use crate::testing::{self, Fake};

const WINDOW: Size<Points> = Size {
    width: px(1280.0),
    height: px(800.0),
};
const SOON: Duration = Duration::from_secs(2);

fn start(storage: Arc<MemoryStorage>) -> Headless {
    start_on(storage, Arc::default(), false)
}

/// The app on the test world or, `empty`, on what `storage` has, with `fake`
/// in OMP's place.
fn start_on(storage: Arc<MemoryStorage>, fake: Arc<Fake>, empty: bool) -> Headless {
    start_with(storage, fake, empty, None)
}

/// The same, with a folder for the app's own files.
fn start_with(
    storage: Arc<MemoryStorage>,
    fake: Arc<Fake>,
    empty: bool,
    files: Option<PathBuf>,
) -> Headless {
    let mut app = Headless::start(config(storage, fake, empty, files)).unwrap();
    app.wait_for("label:File").unwrap();
    app
}

fn config(
    storage: Arc<MemoryStorage>,
    fake: Arc<Fake>,
    empty: bool,
    files: Option<PathBuf>,
) -> EngineConfig {
    config_of(testing::root(fake, empty), storage, files)
}

fn config_of(
    root: nsh_engine::Root,
    storage: Arc<MemoryStorage>,
    files: Option<PathBuf>,
) -> EngineConfig {
    let mut config = EngineConfig::new(root);
    config.data_dir = files;
    config.viewport = WINDOW;
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.storage = Some(storage);
    config.clock = Clock::manual(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    config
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

/// Has popups go where a screen much larger than the window has the room for
/// them, as Linux does.
fn on_a_large_screen(app: &Headless) {
    let control = app.engine().control();
    for view in app.screen().layout_nodes() {
        if view.parent == nsh_core::ROOT_ID {
            control.set_root_overlay_room(view.id, Some(size(px(4000.0), px(4000.0))));
        }
    }
}

/// The tab called `title`, dragged up and out of the window.
fn tear_off(app: &mut Headless, title: &str) {
    let tab = format!("role:tab >> text:{title}");
    let out = point(px(200.0), px(-400.0));
    app.drag(&tab, out, DragOptions::default()).unwrap();
}

#[test]
fn the_windows_of_the_last_run_open_again() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    app.wait_for("role:tab >> text:Fix login").unwrap();
    tear_off(&mut app, "Fix login");
    seconds(&mut app, 1);
    assert!(storage.entries()[LAYOUT_KEY].contains("h(t(thread-1*))"));

    // Closed at the main window, all of them go, and the tabs stay where
    // they are: as they are back, and in the next run.
    app.press_window_close("main").unwrap();
    assert!(app.window_ids().unwrap().is_empty());
    app.reopen().unwrap();
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);
    app.quit_request().unwrap();
    app.press("label:Quit").unwrap();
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
}

#[test]
fn a_message_goes_out_waits_or_stops_the_turn() {
    let mut app = fresh();
    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up the logs").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("role:tab >> text:Tidy up the logs").unwrap();
    // It runs folded; pointed at, the composer opens with its stop cell.
    app.wait_for("label:Stop").unwrap();
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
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
