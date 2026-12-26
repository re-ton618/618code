//! Pictures in what an agent writes: that they show, when they are looked for,
//! and what a press on one does.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use image::{ImageFormat, RgbImage};
use nsh_core::MountItem;
use nsh_core::file_dialog::FileRequest;
use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

use super::agents::{AUDIO, FRAME, app, chunk, result, send};
use super::folder::wait_for_git;
use super::{bounds, count, gone, seconds, start_with};
use crate::storage::WORK_KEY;
use crate::testing::{Fake, Folder};

const SHOT: &str = "label:Open The sign-in page";

/// A folder with a picture of that size, and how an answer shows it.
fn with_picture(name: &str, width: u32, height: u32) -> (Folder, String) {
    let folder = Folder::new(name, &[("a", "")]);
    put(&folder, width, height);
    // Markdown takes a backslash for a sign of its own.
    let at = folder.to_str().unwrap().replace('\\', "/");
    let shows = format!("![The sign-in page]({at}/shot.png)");
    (folder, shows)
}

fn put(folder: &Folder, width: u32, height: u32) {
    let picture = RgbImage::new(width, height);
    let at = folder.join("shot.png");
    picture.save_with_format(at, ImageFormat::Png).unwrap();
}

/// The app with an answer that says `text`, which goes on.
fn says(text: &str) -> (Headless, Arc<Fake>, String) {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Show it");
    fake.says(chunk(text));
    app.wait_for("label:Working").unwrap();
    (app, fake, prompt)
}

fn comes(app: &mut Headless, selector: &str) {
    wait_for_git(app, selector, |app| count(app, selector) > 0);
}

#[test]
fn a_picture_shows_in_the_answer_and_opens_large() {
    let (folder, shows) = with_picture("shown-large", 1_600, 1_000);
    let (mut app, _, _) = says(&format!("Here it is:\n{shows}\nIt is done."));
    comes(&mut app, SHOT);
    // Under the words before it, over the ones after it, and over its own.
    app.wait_for("text:Here it is:").unwrap();
    app.wait_for("text:It is done.").unwrap();
    let at = bounds(&app, SHOT);
    assert!((at.size.height.0 - 422.0).abs() < 1.5, "{at:?}");
    assert!((at.size.width.0 - 674.0).abs() < 1.5, "{at:?}");
    let end = at.origin.y.0 + at.size.height.0;
    assert!(bounds(&app, "text:The sign-in page").origin.y.0 >= end);

    app.press(SHOT).unwrap();
    app.wait_for("label:Copy path").unwrap();
    app.press("label:Copy path").unwrap();
    let copied = app.screen().clipboard().map(PathBuf::from);
    let path = copied.unwrap();
    assert_eq!(path, folder.join("shot.png"));
    // Else the system is not asked for anything.
    app.on_open_dialog(Vec::new()).unwrap();
    app.press("label:Open file").unwrap();
    let opened = [FileRequest::OpenPath(path)];
    assert_eq!(app.screen().file_requests(), opened);
    app.press_key("escape").unwrap();
    gone(&mut app, "label:Copy path");
    app.press(SHOT).unwrap();
    app.wait_for("label:Copy path").unwrap();
    app.press_at("label:Close", point(px(4.0), px(4.0)))
        .unwrap();
    gone(&mut app, "label:Copy path");
}

#[test]
fn a_small_picture_is_no_larger_than_it_is() {
    let (_folder, shows) = with_picture("shown-small", 60, 30);
    let (mut app, _, _) = says(&shows);
    comes(&mut app, SHOT);
    let size = bounds(&app, SHOT).size;
    assert_eq!((size.width.0, size.height.0), (62.0, 32.0));
}

#[test]
fn a_picture_that_is_not_there_says_so_until_it_is() {
    let folder = Folder::new("shown-later", &[("a", "")]);
    let path = folder.join("shot.png");
    let (mut app, fake, prompt) = says(&format!("![The sign-in page]({})", path.display()));
    comes(&mut app, "text:picture not found");
    app.wait_for("text:The sign-in page").unwrap();
    put(&folder, 60, 30);
    seconds(&mut app, 1);
    assert_eq!(count(&app, SHOT), 0);
    // It is looked for again as the turn ends.
    fake.says(result(&prompt));
    comes(&mut app, SHOT);
    assert_eq!(count(&app, "text:picture not found"), 0);
}

#[test]
fn a_picture_among_words_is_what_it_shows_in_words() {
    let (_folder, shows) = with_picture("shown-words", 60, 30);
    let (mut app, _, _) = says(&format!("See {shows} for all of it."));
    app.wait_for("text:See The sign-in page for all of it.")
        .unwrap();
    seconds(&mut app, 1);
    assert_eq!(count(&app, SHOT), 0);
}

#[test]
fn a_picture_is_found_by_what_it_shows() {
    let (_folder, shows) = with_picture("shown-found", 60, 30);
    let (mut app, _, _) = says(&format!("Look:\n\n{shows}"));
    comes(&mut app, SHOT);
    app.press_key("ctrl+f").unwrap();
    app.type_text("label:Find in the thread", "sign-in")
        .unwrap();
    app.wait_for("text:1 of 1").unwrap();
    comes(&mut app, SHOT);
    app.wait_for("text:sign-in").unwrap();
}

#[test]
fn a_picture_stays_as_it_is_while_the_text_around_it_grows() {
    let (_folder, shows) = with_picture("shown-stays", 60, 30);
    for around in ["{}\n\nIt goes", "- {}\n- It goes"] {
        let (mut app, fake, _) = says(&around.replace("{}", &shows));
        comes(&mut app, SHOT);
        seconds(&mut app, 1);
        let images: Arc<Mutex<usize>> = Arc::default();
        let seen = images.clone();
        app.observe(move |_, batch| {
            let made = |item: &&MountItem| format!("{item:?}").contains("shot.png");
            *seen.lock().unwrap() += batch.items.iter().filter(made).count();
        });
        for _ in 0..30 {
            fake.says(chunk(" on and"));
            app.run_for(FRAME).unwrap();
        }
        app.wait_for("text:/on and on and/").unwrap();
        assert_eq!(*images.lock().unwrap(), 0, "{around}");
        assert_eq!(count(&app, SHOT), 1);
    }
}

#[test]
fn an_address_is_not_looked_at_before_it_is_whole() {
    let (_folder, shows) = with_picture("shown-typed", 60, 30);
    let address = shows.split(['(', ')']).nth(1).unwrap().to_owned();
    for text in [
        shows.clone(),
        format!("![The sign-in page][it]\n\n[it]: {address}\n"),
        format!("<img src=\"{address}\" alt=\"The sign-in page\">"),
    ] {
        let (mut app, fake, _) = says(&text[..1]);
        for letter in text[1..].chars() {
            fake.says(chunk(&letter.to_string()));
            app.run_for(FRAME).unwrap();
            assert_eq!(count(&app, "text:picture not found"), 0, "{text}");
        }
        fake.says(chunk("\n\nDone."));
        comes(&mut app, SHOT);
    }
}

/// The widths of the pictures in the thread, from its top.
fn widths(app: &Headless) -> Vec<f32> {
    let width = |at| bounds(app, &format!("{SHOT} >> nth={at}")).size.width.0;
    (0..count(app, SHOT)).map(|at| width(at) - 2.0).collect()
}

/// What the agent keeps of a conversation: this many answers that say `text`.
fn session(answers: usize, text: &str) -> String {
    let mut lines = vec![json!({
        "type": "session", "version": 3, "id": "s-1", "timestamp": "2026-12-24T23:41:55.652Z",
        "cwd": "/home/me/app",
    })];
    let says = |role: &str, text: &str, at: usize| {
        let parent = at.checked_sub(1).map(|at| format!("e{at}"));
        let mut message = json!({
            "role": role, "content": [{ "type": "text", "text": text }],
            "timestamp": 1_798_155_716_000_i64 + at as i64,
        });
        if role == "assistant" {
            message["stopReason"] = "stop".into();
        }
        json!({
            "type": "message", "id": format!("e{at}"), "parentId": parent,
            "timestamp": "2026-12-24T23:41:56.256Z", "message": message,
        })
    };
    for at in 0..answers {
        lines.push(says("user", "Draw it", at * 2));
        lines.push(says("assistant", text, at * 2 + 1));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn an_answer_keeps_its_picture_whatever_is_drawn_under_that_name_later() {
    let (folder, shows) = with_picture("shown-kept", 60, 30);
    let file = "-app/2026_s-1.jsonl";
    let sessions = Folder::new("shown-kept-sessions", &[(file, &session(0, ""))]);
    let data = Folder::new("shown-kept-data", &[("a", "")]);
    let work = json!({
        "projects": [{ "id": 0, "folder": "/home/me/app" }], "next_thread": 9,
        "threads": [{
            "id": 1, "title": "Charts", "project": 0, "profile": 0, "agent": "omp",
            "model": "acme/one", "effort": "low", "permission": "full", "session": "s-1",
            "changed_at": 1_798_155_825_000_i64, "archived": false,
        }],
    });
    let storage = MemoryStorage::new([(WORK_KEY.to_owned(), work.to_string())]);
    let start = |fake: &Arc<Fake>| {
        *fake.sessions.lock().unwrap() = sessions.to_path_buf();
        let files = Some(data.to_path_buf());
        let mut app = start_with(storage.clone(), fake.clone(), true, files);
        app.press("label:/^Charts/").unwrap();
        app.wait_for("label:Message").unwrap();
        app
    };
    let fake = Arc::new(Fake::default());
    let mut app = start(&fake);
    for (turn, width) in [60, 90, 120].into_iter().enumerate() {
        put(&folder, width, 30);
        app.type_text("label:Message", "Draw it").unwrap();
        app.press("label:Send").unwrap();
        wait_for_git(&mut app, "its agent", |_| fake.started() == 1);
        fake.is_ready("acme/one");
        let prompt = std::cell::RefCell::new(None);
        wait_for_git(&mut app, "the message", |_| {
            let told = Fake::prompt(&fake.told());
            *prompt.borrow_mut() = told;
            prompt.borrow().is_some()
        });
        fake.says(chunk(&shows));
        // It is taken as it is written, and once more as that is whole.
        wait_for_git(&mut app, "its picture", |app| widths(app).len() == turn + 1);
        put(&folder, width + 5, 30);
        fake.says(result(&prompt.take().unwrap()));
        let expected = [65.0, 95.0, 125.0][..=turn].to_vec();
        wait_for_git(&mut app, "the last of it", |app| widths(app) == expected);
    }
    std::fs::remove_file(folder.join("shot.png")).unwrap();
    app.quit_request().unwrap();
    drop(app);
    std::fs::write(sessions.join(file), session(3, &shows)).unwrap();
    let mut app = start(&Arc::default());
    let all = [65.0, 95.0, 125.0];
    wait_for_git(&mut app, "what was drawn", |app| widths(app) == all);
}
