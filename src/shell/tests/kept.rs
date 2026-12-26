//! What is kept for the next run, and what the user is told where something
//! cannot be.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use nsh_core::PasteEvent;
use serde_json::{Value, json};

use super::*;
use crate::storage::WORK_KEY;
use crate::testing::Folder;

const FIELD: &str = "label:Message";
const UNKEPT: &str = "will not be there after a restart";

fn value(storage: &MemoryStorage, key: &str) -> Value {
    serde_json::from_str(&storage.entries()[key]).unwrap()
}

fn holding(entries: &[(&str, &Value)]) -> Arc<MemoryStorage> {
    let entries = entries
        .iter()
        .map(|(key, of)| ((*key).to_owned(), of.to_string()));
    MemoryStorage::new(entries)
}

/// Two threads, one of an agent that is not known yet.
fn work() -> Value {
    let thread = |id: u32, title: &str, agent: &str| {
        json!({"id": id, "title": title, "project": 0, "profile": 0, "model": "a/b",
            "effort": "low", "permission": "ask", "session": format!("s-{id}"),
            "changed_at": 5, "agent": agent, "draft": format!("Draft {id}")})
    };
    json!({"projects": [{"id": 0, "folder": "/nowhere/harbor"}], "next_thread": 3,
        "threads": [thread(1, "Known", "omp"), thread(2, "Later", "claude")]})
}

fn settings() -> Value {
    let profile = |id: u32, name: &str, agent: &str| {
        json!({"id": id, "name": name, "model": "a/b", "effort": "low",
            "permission": "ask", "agent": agent})
    };
    json!({"theme": "light-modern", "volume": 55, "when_closed": "hide",
        "alerts": {"finished_sound": false, "failed": "loud"},
        "profiles": [profile(0, "Mine", "omp"), profile(1, "Later", "claude")]})
}

/// Whether some text on screen has these words.
fn says(app: &Headless, words: &str) -> bool {
    count(app, &format!("text:/{words}/")) > 0
}

/// Something is typed, and kept.
fn types(app: &mut Headless, text: &str) {
    app.type_text(FIELD, text).unwrap();
    seconds(app, 3);
}

/// The copies of what stood under `key`, the first one first.
fn copies(folder: &Folder, key: &str) -> Vec<Value> {
    let files = std::fs::read_dir(folder.join("unread"))
        .into_iter()
        .flatten();
    let files = files.map(|file| file.unwrap().path());
    let of = |path: &PathBuf| {
        let name = path.file_name().unwrap().to_str().unwrap();
        name.starts_with(key)
    };
    let mut files: Vec<_> = files.filter(of).collect();
    files.sort();
    let read = files
        .iter()
        .map(|file| std::fs::read_to_string(file).unwrap());
    let read = read.map(|of| serde_json::from_str(&of).unwrap_or(Value::String(of)));
    read.collect()
}

/// A run of the app on what is kept.
fn run(storage: &Arc<MemoryStorage>, folder: &Folder) -> Headless {
    let files = Some(folder.to_path_buf());
    start_with(storage.clone(), Arc::default(), true, files)
}

#[test]
fn a_save_that_would_lose_something_is_copied_before_it_is_written_over() {
    let folder = Folder::new("kept-copy", &[("a", "")]);
    let mut work = work();
    let settings = settings();
    let storage = holding(&[(WORK_KEY, &work), (SETTINGS_KEY, &settings)]);
    let change = |text: &str| {
        let mut app = run(&storage, &folder);
        app.wait_for("text:Known").unwrap();
        assert!(!app.shows("Later"));
        app.press("text:Known >> nth=0").unwrap();
        types(&mut app, text);
        app.press("label:File").unwrap();
        app.press("text:Always full size").unwrap();
        seconds(&mut app, 1);
    };
    // Twice, before it changes anything: one is enough.
    drop(run(&storage, &folder));
    change("One");
    assert_eq!(
        copies(&folder, SETTINGS_KEY),
        std::slice::from_ref(&settings)
    );
    let now = value(&storage, SETTINGS_KEY);
    assert_eq!(now["theme"], "light-modern");
    assert_eq!(
        (&now["volume"], &now["when_closed"]),
        (&json!(55), &json!("go-on"))
    );
    assert_eq!(now["working_composer"], "full");
    assert_eq!(now["alerts"]["finished_sound"], false);
    assert_eq!(now["alerts"]["failed"], true);
    assert_eq!(now["profiles"], profiles_with_defaults(&settings));
    // What was passed over is there as it was: nothing of it is lost.
    let thread = |storage: &MemoryStorage| value(storage, WORK_KEY)["threads"][1].clone();
    assert_eq!(thread(&storage), work["threads"][1]);
    assert!(copies(&folder, WORK_KEY).is_empty());

    // Each that loses something has a copy of its own, beside the others.
    work["threads"] = json!({"1": "in another shape"});
    let mut all = Vec::new();
    for turn in 0..12 {
        work["next_thread"] = json!(turn);
        let kept = [(WORK_KEY.to_owned(), work.to_string())];
        drop(run(&MemoryStorage::new(kept), &folder));
        all.push(work.clone());
        assert_eq!(
            copies(&folder, WORK_KEY),
            all[all.len().saturating_sub(10)..]
        );
    }
    assert_eq!(copies(&folder, SETTINGS_KEY).len(), 1);
}

/// As they are written again, what was not there with its default.
fn profiles_with_defaults(settings: &Value) -> Value {
    let mut profiles = settings["profiles"].clone();
    profiles[0]["limits"] = json!({"warn": null, "stop": null});
    profiles
}

#[test]
fn a_save_that_is_no_save_is_copied_too() {
    let folder = Folder::new("kept-broken", &[("a", "")]);
    let entries = [
        (WORK_KEY.to_owned(), "{\"threads\":[".to_owned()),
        (LAYOUT_KEY.to_owned(), "{\"windows\":3}".to_owned()),
    ];
    drop(run(&MemoryStorage::new(entries), &folder));
    assert_eq!(copies(&folder, WORK_KEY), [json!("{\"threads\":[")]);
    assert_eq!(copies(&folder, LAYOUT_KEY), [json!({"windows": 3})]);
}

#[test]
fn the_tab_of_a_thread_that_is_passed_over_says_so() {
    let layout = json!({"windows": [{"id": 0, "layout": "h(t(thread-1,thread-2*))",
        "focus": "thread-2", "sidebar": {"shown": true, "share": 0.2}}]});
    let storage = holding(&[(WORK_KEY, &work()), (LAYOUT_KEY, &layout)]);
    let mut app = start_on(storage.clone(), Arc::default(), true);
    app.wait_for("text:/made by a newer 618code/").unwrap();
    app.wait_for("role:tab >> text:Later").unwrap();
    assert!(!app.shows("Start with") && count(&app, FIELD) == 0);
    app.press("role:tab >> text:Known").unwrap();
    app.wait_for(FIELD).unwrap();
    drop(app);
    let kept = value(&storage, LAYOUT_KEY);
    assert_eq!(kept["windows"][0]["layout"], "h(t(thread-1*,thread-2))");
}

/// Something else that takes this much room.
fn filler(size: usize) -> (String, String) {
    ("filler".to_owned(), "x".repeat(size))
}

fn log() -> String {
    "2026-12-24 12:00:00 INFO harbor: request took 12ms\n".repeat(110_000)
}

/// What is in the files beside the save.
fn files(folder: &Folder) -> Vec<String> {
    let files = std::fs::read_dir(folder.join("texts")).unwrap();
    let read = files.map(|file| std::fs::read_to_string(file.unwrap().path()));
    read.collect::<Result<_, _>>().unwrap()
}

/// The app on NSH's own files, as a user has it, with a thread in front.
fn on_disk(folder: &Folder) -> Headless {
    let mut config = EngineConfig::new(testing::root(Arc::default(), true));
    config.data_dir = Some(folder.to_path_buf());
    config.viewport = WINDOW;
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.clock = Clock::manual(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:File").unwrap();
    app
}

const PASTED: &str = "Pasted, 110k lines";

/// A folder of the app's, in which a huge paste waits in a message box.
fn a_text_waits(name: &str) -> Folder {
    let folder = Folder::new(name, &[("a", "")]);
    let layout = json!({"windows": [{"id": 0, "layout": "h(t(thread-1*))",
        "focus": "thread-1", "sidebar": {"shown": true, "share": 0.2}}]});
    let mut work = work();
    work["threads"].as_array_mut().unwrap().pop();
    work["threads"][0]["session"] = json!(null);
    let all = json!({WORK_KEY: work.to_string(), LAYOUT_KEY: layout.to_string()});
    std::fs::write(folder.join("storage.json"), all.to_string()).unwrap();
    let mut app = on_disk(&folder);
    app.paste(FIELD, &PasteEvent::new(log())).unwrap();
    seconds(&mut app, 3);
    assert!(!says(&app, UNKEPT));
    drop(app);
    assert!(files(&folder) == [log()]);
    assert!(kept(&folder).len() < 10_000);
    folder
}

fn kept(folder: &Folder) -> String {
    let log = std::fs::read_to_string(folder.join("storage.log")).unwrap_or_default();
    std::fs::read_to_string(folder.join("storage.json")).unwrap() + &log
}

fn text(folder: &Folder) -> PathBuf {
    let mut files = std::fs::read_dir(folder.join("texts")).unwrap();
    files.next().unwrap().unwrap().path()
}

/// Nobody named the text for so many days.
fn ages(folder: &Folder, days: u64) {
    is_old(&text(folder), days);
}

fn is_old(file: &Path, days: u64) {
    let then = SystemTime::now() - Duration::from_hours(24 * days);
    let file = std::fs::File::options().write(true).open(file);
    file.unwrap().set_modified(then).unwrap();
}

/// How old it is by now, in days.
fn age(folder: &Folder) -> u64 {
    days(&text(folder))
}

fn days(file: &Path) -> u64 {
    let at = file.metadata().unwrap().modified().unwrap();
    at.elapsed().unwrap_or_default().as_secs() / 86_400
}

#[test]
fn a_huge_paste_is_there_again_and_its_file_goes_some_days_after_it() {
    let folder = a_text_waits("kept-texts");
    ages(&folder, 30);
    let mut app = on_disk(&folder);
    app.wait_for(&format!("text:{PASTED}")).unwrap();
    assert_eq!(age(&folder), 0, "it is named");
    // Each save that names it does so.
    ages(&folder, 30);
    types(&mut app, "a");
    assert_eq!(age(&folder), 0);
    app.press("label:Remove pasted text").unwrap();
    types(&mut app, "b");
    drop(app);

    ages(&folder, 5);
    drop(on_disk(&folder));
    assert_eq!(files(&folder).len(), 1);
    // Something on disk that names it may be needed yet.
    let name = text(&folder).file_name().unwrap().to_owned();
    let aside = folder.join("storage.json.corrupt");
    let copy = folder.join("unread").join(format!("{WORK_KEY}.1.json"));
    std::fs::create_dir_all(folder.join("unread")).unwrap();
    for at in [aside, copy] {
        std::fs::write(&at, name.to_str().unwrap()).unwrap();
        ages(&folder, 30);
        drop(on_disk(&folder));
        assert_eq!(files(&folder).len(), 1, "{at:?}");
        std::fs::remove_file(at).unwrap();
    }
    ages(&folder, 30);
    drop(on_disk(&folder));
    assert!(files(&folder).is_empty());
}

#[test]
fn of_many_texts_only_those_go_that_nothing_named_for_days() {
    let folder = Folder::new("kept-many-texts", &[("a", "")]);
    let texts = folder.join("texts");
    std::fs::create_dir_all(&texts).unwrap();
    std::fs::create_dir_all(folder.join("unread")).unwrap();
    let (sent, later) = ("4e20-00000000000000a1", "4e20-00000000000000a2");
    let copied = ["4e20-00000000000000b1", "4e20-00000000000000b2"];
    let (left, new) = ("4e20-00000000000000c1", "4e20-00000000000000c2");
    let (part, strange) = ("4e20-00000000000000c3.part", "notes-for-me.txt");
    let named = [sent, later, copied[0], copied[1]];
    for name in named.into_iter().chain([left, new, part, strange]) {
        std::fs::write(texts.join(name), name).unwrap();
        is_old(&texts.join(name), if name == new { 7 } else { 30 });
    }
    let names = |name: &str| format!("\u{f618}long text {name}");
    let mut work = work();
    work["threads"].as_array_mut().unwrap().pop();
    work["threads"][0]["typed"] = json!([[5, names(sent)]]);
    // A later build named one where this one does not look.
    work["threads"][0]["later"] = json!([names(later)]);
    for (turn, name) in copied.into_iter().enumerate() {
        let copy = format!("unread/{WORK_KEY}.{turn}.json");
        std::fs::write(folder.join(copy), names(name)).unwrap();
    }

    drop(run(&holding(&[(WORK_KEY, &work)]), &folder));
    let files = std::fs::read_dir(&texts).unwrap().map(|file| {
        let file = file.unwrap();
        (file.file_name().into_string().unwrap(), days(&file.path()))
    });
    let mut files: Vec<_> = files.collect();
    files.sort();
    let now = named.map(|name| (name, 0)).into_iter();
    let stay = now.chain([(new, 7), (strange, 30)]);
    let stay: Vec<_> = stay.map(|(name, days)| (name.to_owned(), days)).collect();
    assert_eq!(files, stay);
}

#[cfg(unix)]
#[test]
fn no_text_is_deleted_where_the_save_is_not_read_whole() {
    let folder = a_text_waits("kept-not-whole");
    let at = folder.join("storage.json");
    let is_there = || {
        assert_eq!(files(&folder).len(), 1);
        ages(&folder, 30);
    };
    // Not at all, for once.
    let save = std::fs::read(&at).unwrap();
    std::fs::set_permissions(&at, PermissionsExt::from_mode(0o000)).unwrap();
    ages(&folder, 30);
    let mut app = on_disk(&folder);
    assert!(!app.shows("Known"));
    app.quit_request().unwrap();
    seconds(&mut app, 2);
    drop(app);
    std::fs::set_permissions(&at, PermissionsExt::from_mode(0o644)).unwrap();
    is_there();
    let app = on_disk(&folder);
    assert!(app.shows(PASTED));
    drop(app);

    // A thread of a later version, whatever it names.
    let mut all: Value = serde_json::from_slice(&save).unwrap();
    all[WORK_KEY] = json!(work().to_string());
    std::fs::write(&at, all.to_string()).unwrap();
    let _ = std::fs::remove_file(folder.join("storage.log"));
    ages(&folder, 30);
    drop(on_disk(&folder));
    is_there();

    // Broken, it is set aside, and names it there.
    std::fs::write(&at, &save[..save.len() - 5]).unwrap();
    for _ in 0..3 {
        drop(on_disk(&folder));
        is_there();
    }
}

#[cfg(unix)]
#[test]
fn a_text_that_cannot_be_read_for_once_is_there_the_next_time() {
    let folder = a_text_waits("kept-unread-text");
    std::fs::set_permissions(text(&folder), PermissionsExt::from_mode(0o000)).unwrap();
    for _ in 0..2 {
        let mut app = on_disk(&folder);
        app.wait_for("text:/could not be read/").unwrap();
        // Nothing goes out without it, nor is it opened.
        types(&mut app, "a");
        assert_eq!(count(&app, "label:Send"), 1);
        app.press("label:Send").unwrap();
        app.press("label:Open pasted text").unwrap();
        seconds(&mut app, 3);
        assert!(says(&app, "could not be read"));
    }
    std::fs::set_permissions(text(&folder), PermissionsExt::from_mode(0o600)).unwrap();
    let app = on_disk(&folder);
    assert!(app.shows(PASTED));
    drop(app);
    assert!(files(&folder) == [log()]);
}

#[test]
fn a_text_that_cannot_be_kept_is_told_of_and_keeps_nothing_else_from_it() {
    let storage = MemoryStorage::new(None);
    // The app has no folder here.
    let mut app = start(storage.clone());
    app.paste(FIELD, &PasteEvent::new(log())).unwrap();
    seconds(&mut app, 3);
    app.wait_for(&format!("text:/{UNKEPT}/")).unwrap();
    app.press("label:New thread").unwrap();
    types(&mut app, "Another one entirely");
    assert!(storage.entries()[WORK_KEY].contains("Another one entirely"));

    // Put away, it is told no more, until there is another reason.
    app.press("label:Dismiss").unwrap();
    types(&mut app, " and more");
    assert!(!says(&app, UNKEPT));
}

#[test]
fn a_message_too_long_to_stand_in_the_save_is_told_of_and_keeps_nothing_else_from_it() {
    let folder = Folder::new("kept-typed", &[("a", "")]);
    let storage = holding(&[(WORK_KEY, &work())]);
    let mut app = run(&storage, &folder);
    app.press("text:Known >> nth=0").unwrap();
    app.paste(FIELD, &PasteEvent::new(log())).unwrap();
    app.press("label:Open pasted text").unwrap();
    seconds(&mut app, 3);
    app.wait_for(&format!("text:/{UNKEPT}/")).unwrap();
    assert!(value(&storage, WORK_KEY)["threads"][0]["muted"] == false);
}

#[test]
fn a_save_that_is_refused_is_told_of() {
    let storage = MemoryStorage::new([filler(5 * 1024 * 1024 - 200)]);
    let mut app = start(storage.clone());
    types(&mut app, "One");
    app.wait_for(&format!("text:/{UNKEPT}/")).unwrap();
    assert!(!storage.entries().contains_key(WORK_KEY));
}

#[test]
fn the_threads_are_kept_as_the_app_ends_whatever_told_of_a_change() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    seconds(&mut app, 3);
    assert!(!storage.entries().contains_key(WORK_KEY));
    drop(app);
    assert!(storage.entries()[WORK_KEY].contains("Fix login"));
}
