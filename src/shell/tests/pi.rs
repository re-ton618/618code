//! Pi beside OMP: its profile, a thread of it, and what is told where one
//! cannot have what the other has.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;

use super::agents::{AUDIO, chunk, send};
use super::{gone, start_on};
use crate::storage::{SETTINGS_KEY, WORK_KEY};
use crate::testing::Fake;

const SOON: Duration = Duration::from_secs(5);

/// The app with both agents, once Pi told what it offers.
fn both() -> (Headless, Arc<Fake>, Arc<Fake>, Arc<MemoryStorage>) {
    let pi = Arc::new(Fake::default());
    let version = ("--version".to_owned(), "1.10.0\n".to_owned());
    pi.prints.lock().unwrap().extend([version]);
    let omp = Arc::new(Fake::beside(pi.clone()));
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), omp.clone(), false);
    app.wait_until("Pi is asked", SOON, |_| pi.started() == 1)
        .unwrap();
    let model = json!({
        "provider": "acme", "id": "a/one", "name": "Acme One", "reasoning": true,
        "contextWindow": 1000,
    });
    let state = json!({ "model": model, "thinkingLevel": "low" });
    for (id, data) in [("state", state), ("models", json!({ "models": [model] }))] {
        pi.says(json!({ "type": "response", "id": id, "success": true, "data": data }));
    }
    app.wait_until("it is gone", SOON, |_| pi.ended(0)).unwrap();
    (app, omp, pi, storage)
}

fn open_profiles(app: &mut Headless) {
    app.press("label:Settings").unwrap();
    app.press("label:Profiles").unwrap();
}

/// Has Pi run the profile that is the `nth` of OMP's on its page.
fn give_to_pi(app: &mut Headless, nth: usize) {
    open_profiles(app);
    app.press(&format!("label:/^OMP \u{b7} / >> nth={nth}"))
        .unwrap();
    app.press("label:Pi").unwrap();
    app.press("text:Acme One").unwrap();
    app.wait_for("text:Pi \u{b7} Acme One").unwrap();
}

#[test]
fn a_profile_is_given_to_pi_and_its_threads_run_beside_omps() {
    let (mut app, omp, pi, storage) = both();
    give_to_pi(&mut app, 0);
    app.wait_for("text:/^Pi never asks before it uses a tool/")
        .unwrap();
    super::seconds(&mut app, 1);
    let kept = storage.entries()[SETTINGS_KEY].clone();
    assert!(kept.contains(r#""model":"acme/a/one""#) && kept.contains(r#""agent":"pi""#));

    // A new thread is of it.
    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up").unwrap();
    app.press("label:Send").unwrap();
    app.wait_until("it is started", SOON, |_| pi.started() == 2)
        .unwrap();
    let args = "--mode rpc --model acme/a/one --thinking medium";
    assert!(pi.args().starts_with(args));
    pi.is_ready("acme/a/one");
    let prompt = RefCell::new(None);
    app.wait_until("it is prompted", SOON, |_| {
        let mut prompt = prompt.borrow_mut();
        *prompt = Fake::prompt(&pi.told());
        prompt.is_some()
    })
    .unwrap();
    let prompt = prompt.take().unwrap();

    // One of OMP's goes on beside it.
    let started = omp.started();
    send(&mut app, &omp, AUDIO, "Go on");
    assert_eq!((omp.started(), pi.started()), (started + 1, 2));
    omp.says(chunk("From OMP"));
    app.wait_for("text:From OMP").unwrap();

    pi.says(json!({
        "id": prompt, "type": "response", "command": "prompt", "success": true,
        "data": { "disposition": "started" },
    }));
    pi.says(json!({ "type": "agent_start" }));
    pi.says(chunk("From Pi"));
    app.press("role:tab >> text:Tidy up").unwrap();
    app.wait_for("text:From Pi").unwrap();
    pi.says(json!({ "type": "agent_settled", "aborted": false }));
    app.wait_for("label:/^Turn: /").unwrap();
    super::seconds(&mut app, 1);
    let kept = &storage.entries()[WORK_KEY];
    assert!(kept.contains(r#""agent":"pi""#) && kept.contains(r#""agent":"omp""#));
}

#[test]
fn a_thread_that_has_begun_says_that_it_stays_with_its_agent() {
    let (mut app, _, pi, _) = both();
    // The second one: threads that run have the first.
    give_to_pi(&mut app, 1);
    app.press("role:tab >> text:Fix login").unwrap();
    // It runs folded, and opens as it is pointed at.
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    app.press("label:Model").unwrap();
    app.press("label:Google").unwrap();
    app.wait_for("text:/^OMP keeps the conversation of this thread/")
        .unwrap();
    // It is as it was.
    app.wait_for("label:Permission: Ask first").unwrap();
    // The way to one that is Pi's.
    app.press("label:Start a new thread").unwrap();
    app.wait_for("text:/^Acme One .*Full access$/").unwrap();
    gone(&mut app, "text:/^OMP keeps the conversation/");
    assert_eq!(pi.started(), 1, "nothing was said to it yet");
}

#[test]
fn the_models_of_each_agent_that_is_there_are_a_press_on_its_logo_away() {
    let (mut app, _, pi, _) = both();
    app.press("label:New thread").unwrap();
    // By the keyboard alone: from the search back to the last logo, and on in
    // the search.
    app.type_text("label:Message", "/model").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("text:Sonnet").unwrap();
    super::seconds(&mut app, 1);
    app.press_key("shift+tab").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("label:Acme One").unwrap();
    super::seconds(&mut app, 1);
    app.press_key("enter").unwrap();
    // No profile is Pi's, and none is needed.
    app.wait_for("text:Message Pi\u{2026}").unwrap();
    app.wait_for("text:/^Acme One .*Full access$/").unwrap();
    // There the menu says why there is no choice.
    app.press("label:Permission: Full access").unwrap();
    app.wait_for("text:/^Pi never asks before it uses a tool/")
        .unwrap();
    app.press_key("escape").unwrap();

    // One that has begun is offered a new one instead.
    app.press("role:tab >> text:Fix login").unwrap();
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    app.press("label:Model").unwrap();
    app.press("label:Pi").unwrap();
    app.wait_for("text:/^OMP keeps the conversation of this thread.*Pi can only begin a new one/")
        .unwrap();
    assert_eq!(super::count(&app, "label:Models"), 0);
    app.press("label:OMP").unwrap();
    app.wait_for("label:Models").unwrap();
    app.press("label:Pi").unwrap();
    app.press("label:Start a new thread").unwrap();
    app.wait_for("text:/^Acme One .*Full access$/").unwrap();
    gone(&mut app, "text:/^OMP keeps the conversation/");
    assert_eq!(pi.started(), 1, "nothing was said to it yet");
}

#[test]
fn without_pi_the_page_says_so_and_the_profile_can_go_to_omp() {
    let omp = Arc::new(Fake::default());
    let models = json!({ "models": [{
        "provider": "acme", "kind": "chat", "selector": "acme/one", "name": "Acme One",
        "contextWindow": 1000, "thinking": ["low", "high"],
    }] });
    let printed = [("models --json".to_owned(), models.to_string())];
    omp.prints.lock().unwrap().extend(printed);
    let kept = json!({
        "profiles": [{ "id": 0, "name": "Quick", "agent": "pi", "model": "acme/a/one" }],
    });
    let work = json!({ "projects": [{ "id": 0, "folder": "/work/harbor" }] });
    let storage = MemoryStorage::new([
        (SETTINGS_KEY.to_owned(), kept.to_string()),
        (WORK_KEY.to_owned(), work.to_string()),
    ]);
    let mut app = start_on(storage, omp, true);
    app.press("label:New thread").unwrap();
    app.wait_for("text:Pi was not found on this computer.")
        .unwrap();
    app.wait_for("label:Look again").unwrap();
    open_profiles(&mut app);
    app.wait_for("text:/^Pi was not found on this computer. Threads with this profile/")
        .unwrap();
    app.press("label:Pi \u{b7} one").unwrap();
    app.press("label:OMP").unwrap();
    app.press("text:Acme One").unwrap();
    gone(&mut app, "text:/^Pi was not found/");
    // An agent that is not there has no logo beside the models.
    app.press("label:OMP \u{b7} Acme One").unwrap();
    app.wait_for("label:Models").unwrap();
    assert_eq!(super::count(&app, "label:Pi"), 0);
}

/// Stopped before OMP was there, a thread has no session, and may go to Pi.
#[test]
fn what_the_first_agent_says_late_is_not_the_seconds() {
    let (mut app, omp, _, storage) = both();
    give_to_pi(&mut app, 1);
    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("role:tab >> text:Tidy up").unwrap();
    app.hover("label:Working").unwrap();
    app.run_for(Duration::from_millis(300)).unwrap();
    app.press("label:Stop").unwrap();
    app.wait_for("text:Stopped").unwrap();
    app.press("label:Model").unwrap();
    app.press("label:Google").unwrap();
    omp.is_ready("anthropic/opus");
    super::seconds(&mut app, 1);
    let kept = &storage.entries()[WORK_KEY];
    assert!(kept.contains(r#""agent":"pi""#), "{kept}");
    assert!(!kept.contains(r#""session":"s-1""#), "{kept}");
}

/// A profile that goes to another agent, or for good, is not whom a thread
/// that has begun is with.
#[test]
fn the_message_box_is_for_the_agent_that_has_the_thread() {
    let (mut app, _, _, _) = both();
    give_to_pi(&mut app, 0);
    app.press(&format!("label:{AUDIO}")).unwrap();
    app.wait_for("text:Message OMP\u{2026}").unwrap();
}
