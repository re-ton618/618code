//! A newer release of the app, as NSH's updater finds it on a page that is made
//! up here. A test is no installed app, so nothing can take its place: what
//! comes of a release that can is in `src/model/updates.rs`, and that it does
//! needs two packaged ones.

use std::thread;
use std::time::Instant;

use nsh_core::platform::{Idiom, Os};
use nsh_testing::{DialogAnswer, StubNetwork, StubResponse, WAIT};

use super::phone_frame::there;
use super::*;
use crate::model::Model;
use crate::model::computer::State;

const PAGE: &str = "https://github.com/someone/app/releases/latest/download/latest.json";

/// What `nsh package` says of the app among its files. Without a key to check
/// them by, it takes what a release says as it is.
struct Packaged;

impl nsh_engine::Assets for Packaged {
    fn read(&self, uri: &str) -> Result<Vec<u8>, String> {
        match uri {
            "asset:/nsh-updater.json" => {
                let says = r#"{"id":"com.example.app","version":"1.0.0","github":"someone/app"}"#;
                Ok(says.into())
            }
            _ => Err(format!("no {uri}")),
        }
    }
}

/// What the page says of `version` of the app called `id`.
fn release(id: &str, version: &str) -> StubResponse {
    let mut says = StubResponse::default();
    says.status = 200;
    says.body = format!(
        r###"{{"id":"{id}","version":"{version}",
            "notes":"## What is new\n- **Faster** starts",
            "platforms":{{"{}":{{"url":"app.tar.gz","sha256":"00"}}}}}}"###,
        nsh_updater::platform()
    )
    .into();
    says
}

/// The app of `config` as version 1.0.0, where its page says this; none where
/// that cannot be reached.
fn packaged(mut config: EngineConfig, says: Option<StubResponse>) -> Headless {
    let says = says.map(|says| (PAGE.to_owned(), says));
    config.assets = Some(Arc::new(Packaged));
    config.network = Some(Arc::new(StubNetwork::new(says)));
    Headless::start(config).unwrap()
}

fn that_reads(storage: Arc<MemoryStorage>, says: Option<StubResponse>) -> Headless {
    let mut app = packaged(config(storage, Arc::default(), false, None), says);
    app.wait_for("label:File").unwrap();
    seconds(&mut app, 6);
    app
}

fn on_a_computer(storage: Arc<MemoryStorage>, newest: Option<&str>) -> Headless {
    that_reads(
        storage,
        newest.map(|newest| release("com.example.app", newest)),
    )
}

fn about(app: &mut Headless) {
    app.press("label:Settings").unwrap();
    app.press("label:About").unwrap();
}

#[test]
fn a_newer_release_is_told_of_in_the_bar_until_it_is_ignored() {
    let storage = MemoryStorage::new(None);
    let cell = "label:Version 1.1.0 is available";
    let mut app = on_a_computer(storage.clone(), Some("1.1.0"));
    app.press(cell).unwrap();
    app.wait_for("text:Faster starts").unwrap();
    app.wait_for("label:Open its page").unwrap();
    app.press("label:Ignore").unwrap();
    gone(&mut app, cell);
    gone(&mut app, "text:Faster starts");
    seconds(&mut app, 3);
    drop(app);

    // The next run does not tell of it either, unless it is asked.
    let mut app = on_a_computer(storage.clone(), Some("1.1.0"));
    assert_eq!(count(&app, cell), 0);
    about(&mut app);
    app.press("label:Look now").unwrap();
    app.wait_for(cell).unwrap();
    drop(app);

    let app = on_a_computer(storage, Some("1.2.0"));
    assert_eq!(count(&app, "label:Version 1.2.0 is available"), 1);
}

#[test]
fn about_says_what_was_found() {
    let says = |mut app: Headless, says: &str| {
        about(&mut app);
        app.wait_for(says).unwrap();
        // The same as the user looks for it, and no window comes up.
        app.press("label:Look now").unwrap();
        app.settle();
        app.wait_for(says).unwrap();
        assert!(app.pending_dialog().is_none());
    };
    let storage = || MemoryStorage::new(None);
    let newest = on_a_computer(storage(), Some("1.0.0"));
    says(newest, "text:This is the newest version");
    says(on_a_computer(storage(), None), "text:/^Not found out: /");
    let mut built = fresh();
    seconds(&mut built, 6);
    about(&mut built);
    built
        .wait_for("text:Built from source, not from a release")
        .unwrap();
    assert_eq!(count(&built, "label:Look now"), 0);
}

#[test]
fn a_page_that_stops_halfway_is_not_waited_for_without_end() {
    let mut half = release("com.example.app", "1.1.0");
    half.body.truncate(9);
    half.open = true;
    let mut app = that_reads(MemoryStorage::new(None), Some(half));
    about(&mut app);
    app.wait_for("text:Looking\u{2026}").unwrap();
    seconds(&mut app, 120);
    app.wait_for("text:Not found out: GitHub does not answer")
        .unwrap();
    app.wait_for("label:Look now").unwrap();
}

#[test]
fn a_release_of_another_app_is_none_of_this_one() {
    let theirs = release("com.example.player", "1.1.0");
    let mut app = that_reads(MemoryStorage::new(None), Some(theirs));
    about(&mut app);
    app.wait_for("text:Not found out: The release is of another app")
        .unwrap();
}

/// The app on a phone, where version 1.1.0 is there.
fn phone(change: fn(&mut Model), files: Option<PathBuf>) -> Headless {
    let mut config = on_a_phone::config("agents", Arc::default(), change);
    config.environment.os = Os::Android;
    config.environment.idiom = Idiom::Phone;
    config.data_dir = files;
    packaged(config, Some(release("com.example.app", "1.1.0")))
}

#[test]
fn a_phone_that_cannot_pair_yet_is_told_of_it_too() {
    let unpaired = |model: &mut Model| model.computer = Some(State::default());
    let mut app = phone(unpaired, None);
    app.wait_for("text:/^This app drives 618code/").unwrap();
    seconds(&mut app, 6);
    app.press("label:Ignore this version").unwrap();
    gone(&mut app, "label:Version 1.1.0 is available");
}

#[test]
fn on_a_phone_its_system_asks_and_skipping_it_there_is_ignoring_it() {
    let cell = "label:Version 1.1.0 is available";
    let files = testing::Folder::new("skips-a-release", &[("keep", "")]);
    let mut app = phone(there, Some(files.to_path_buf()));
    app.answer_dialogs_myself();
    app.wait_for("label:Search threads").unwrap();
    seconds(&mut app, 6);
    let answers = |app: &mut Headless, says: &str| {
        app.press(cell).unwrap();
        app.wait_for("text:Getting version 1.1.0\u{2026}").unwrap();
        assert!(asked(app).contains("Faster"));
        app.answer_dialog(DialogAnswer::Press(says.to_owned()))
            .unwrap();
        app.wait_for_gone("text:/^Getting version/", WAIT).unwrap();
    };
    answers(&mut app, "Remind Me Later");
    app.wait_for(cell).unwrap();
    answers(&mut app, "Skip This Version");
    gone(&mut app, cell);
    // What they told it then is not what they tell it now.
    app.press("label:Settings").unwrap();
    app.press("text:Look for a newer version").unwrap();
    app.wait_for("text:Install it").unwrap();
    app.press("label:Back").unwrap();
    answers(&mut app, "Remind Me Later");
    app.wait_for(cell).unwrap();
}

/// What the phone's system asks, once it does: NSH looks for the release on a
/// thread of its own, which no step waits for.
fn asked(app: &mut Headless) -> String {
    let until = Instant::now() + WAIT;
    loop {
        app.settle();
        if let Some(dialog) = app.pending_dialog() {
            return dialog.message.clone().unwrap_or_default();
        }
        assert!(Instant::now() < until, "it asks nothing");
        thread::sleep(Duration::from_millis(5));
    }
}
