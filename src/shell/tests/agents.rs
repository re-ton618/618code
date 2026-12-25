//! The app with agents that say something: what they tell, from their
//! processes to the screen, and what the user answers, all the way back.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_core::{MountItem, NodeId};
use nsh_testing::{Headless, MemoryStorage};
use serde_json::{Value, json};

use super::{WINDOW, bounds, count, gone, seconds, start_on, tear_off};
use crate::omp::process::Line;
use crate::storage::WORK_KEY;
use crate::testing::Fake;

pub(super) const FRAME: Duration = Duration::from_micros(16_667);
/// A thread at rest.
pub(super) const AUDIO: &str = "How does the audio thread work?";

pub(super) fn app(empty: bool) -> (Headless, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let app = start_on(MemoryStorage::new(None), fake.clone(), empty);
    (app, fake)
}

/// Sends `text` in the thread called `title`, whose process gets ready.
pub(super) fn send(app: &mut Headless, fake: &Fake, title: &str, text: &str) -> String {
    app.press(&format!("label:{title}")).unwrap();
    app.type_text("label:Message", text).unwrap();
    app.press("label:Send").unwrap();
    fake.is_ready("anthropic/opus");
    app.wait_for(&format!("role:tab >> text:{title}")).unwrap();
    let prompt = RefCell::new(None);
    app.wait_until("it is prompted", Duration::from_secs(5), |_| {
        let mut prompt = prompt.borrow_mut();
        *prompt = Fake::prompt(&fake.told());
        prompt.is_some()
    })
    .unwrap();
    prompt.take().unwrap()
}

pub(super) fn chunk(text: &str) -> Value {
    json!({
        "type": "message_update",
        "assistantMessageEvent": { "type": "text_delta", "delta": text },
    })
}

pub(super) fn result(id: &str) -> Value {
    json!({ "type": "prompt_result", "id": id, "status": "completed", "sessionSettled": true })
}

/// All that is said on screen.
fn words(app: &Headless) -> usize {
    app.screen().texts().iter().map(|text| text.len()).sum()
}

#[test]
fn threads_that_stream_at_once_change_the_screen_once_a_frame() {
    let (mut app, fake) = app(false);
    for title in [AUDIO, "Split the renderer", "Release notes for 2.4"] {
        send(&mut app, &fake, title, "Go on");
    }
    app.wait_for("text:6 running").unwrap();
    for process in 0..3 {
        fake.says_from(process, chunk("Here "));
    }
    seconds(&mut app, 1);
    let before = (words(&app), app.work_counts().unwrap().commits);
    for _ in 0..120 {
        for process in 0..3 {
            for _ in 0..3 {
                fake.says_from(process, chunk("it goes "));
            }
        }
        app.run_for(FRAME).unwrap();
    }
    let after = (words(&app), app.work_counts().unwrap().commits);
    assert!(after.0 > before.0);
    let commits = after.1 - before.1;
    // Nine reports a frame are one change, and the list that follows its end
    // may make one more.
    assert!(commits <= 2 * 120, "{commits} commits in 120 frames");
}

/// The view an item of a batch draws anew.
pub(super) fn drawn(item: &MountItem) -> Option<NodeId> {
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
    let (mut app, fake) = app(false);
    draws_nothing_but_its_entry(&mut app, &fake);
}

pub(super) fn draws_nothing_but_its_entry(app: &mut Headless, fake: &Fake) {
    send(app, fake, AUDIO, "How does this work?");
    fake.says(chunk("The decoder fills a ring"));
    app.wait_for("text:/The decoder fills/").unwrap();
    seconds(app, 1);

    let batches: Arc<Mutex<Vec<HashSet<NodeId>>>> = Arc::default();
    let seen = batches.clone();
    app.observe(move |_, batch| {
        let drawn: HashSet<_> = batch.items.iter().filter_map(drawn).collect();
        if !drawn.is_empty() {
            seen.lock().unwrap().push(drawn);
        }
    });
    for _ in 0..60 {
        fake.says(chunk(" and the callback empties it"));
        app.run_for(FRAME).unwrap();
    }
    let batches = std::mem::take(&mut *batches.lock().unwrap());

    // The chat is right of the sidebar, under the tabs and over the bar.
    let (left, top) = {
        let sidebar = bounds(app, "label:Flaky checkout test");
        let tab = bounds(app, "role:tab >> text:Fix login");
        (
            sidebar.origin.x.0 + sidebar.size.width.0,
            tab.origin.y.0 + tab.size.height.0,
        )
    };
    // Past the window's end is what a conversation has out of view.
    let bar = bounds(app, "label:Active threads").origin.y.0..WINDOW.height.0;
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
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Go on");
    fake.says(chunk("One"));
    app.wait_for("text:One").unwrap();
    tear_off(&mut app, AUDIO);
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);
    fake.says(chunk(" and two"));
    app.wait_for("text:One and two").unwrap();

    app.press_window_close("window-1").unwrap();
    assert_eq!(app.window_ids().unwrap(), ["main"]);
    app.wait_for(&format!("role:tab >> text:{AUDIO}")).unwrap();
    assert!(!app.quit());
}

#[test]
fn a_call_is_allowed_on_screen_and_goes_on() {
    let (mut app, fake) = app(false);
    let prompt = send(&mut app, &fake, AUDIO, "Run it");
    fake.says(json!({
        "type": "tool_execution_start", "toolCallId": "c1", "toolName": "bash",
        "args": { "command": "make all" },
    }));
    fake.says(json!({
        "type": "extension_ui_request", "id": "r1", "method": "select", "approval": true,
        "title": "Allow tool: bash\nCommand: make all", "toolCallId": "c1",
        "options": ["Approve", "Approve bash for this session", "Deny"],
    }));
    app.wait_for("label:Always allow").unwrap();
    assert_eq!(count(&app, "label:Running make all"), 0);
    app.press("label:Always allow").unwrap();
    app.wait_for("label:Running make all").unwrap();
    let answer = json!({
        "type": "extension_ui_response", "id": "r1", "value": "Approve bash for this session",
    });
    assert_eq!(fake.told(), [Line::Json(answer)]);

    fake.says(json!({
        "type": "tool_execution_end", "toolCallId": "c1", "toolName": "bash", "isError": false,
        "result": { "content": [{ "type": "text", "text": "built" }] },
    }));
    app.wait_for("label:Ran make all").unwrap();
    app.press("label:Ran make all").unwrap();
    app.wait_for("text:built").unwrap();
    fake.says(result(&prompt));
    gone(&mut app, "label:Stop");
}

#[test]
fn a_form_is_answered_question_by_question() {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Ask me");
    fake.says(json!({
        "type": "extension_ui_request", "id": "r1", "method": "form",
        "html": "<form><fieldset><legend>Checks</legend>\
            <label><input type=checkbox name=c value=ci>CI</label>\
            <label><input type=checkbox name=c value=lint>Lint</label></fieldset>\
            <label>Name <input name=n></label></form>",
    }));
    app.wait_for("label:CI").unwrap();
    app.press("label:CI").unwrap();
    app.press("label:Lint").unwrap();
    app.press("label:CI").unwrap();
    app.press("label:Send answer").unwrap();
    app.wait_for("label:Answered Lint").unwrap();
    app.wait_for("label:Skip").unwrap();
    // It is read first.
    seconds(&mut app, 1);
    app.type_text("label:Message", "Night build").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("label:Answered Night build").unwrap();
    let answer = json!({
        "type": "extension_ui_response", "id": "r1", "data": { "c": ["lint"], "n": "Night build" },
    });
    assert_eq!(fake.told(), [Line::Json(answer)]);
}

#[test]
fn the_first_run_goes_from_a_folder_to_a_thread_that_is_kept() {
    let fake = Arc::new(Fake::default());
    let models = json!({ "models": [{
        "provider": "acme", "kind": "chat", "selector": "acme/one", "name": "Acme One",
        "contextWindow": 1000, "thinking": ["low", "high"],
    }] });
    let roles = json!({ "value": { "default": "acme/one:high" } });
    for (args, printed) in [
        ("models --json", models.to_string()),
        ("config get modelRoles --json", roles.to_string()),
        ("--version", "omp/1.2.3".to_owned()),
    ] {
        fake.prints.lock().unwrap().insert(args.to_owned(), printed);
    }
    let storage = MemoryStorage::new(None);
    let mut app = start_on(storage.clone(), fake.clone(), true);
    app.wait_for("text:No threads yet").unwrap();
    app.on_open_dialog(vec!["/home/me/app".into()]).unwrap();
    app.press("label:New thread >> nth=0").unwrap();
    app.wait_for("text:/^Acme One.*High effort/").unwrap();
    app.type_text("label:Message", "Hello there").unwrap();
    app.press("label:Send").unwrap();
    app.wait_for("role:tab >> text:Hello there").unwrap();
    let args = fake.args();
    assert!(args.starts_with("--mode rpc-ui --approval-mode always-ask"));
    assert!(args.ends_with("--model acme/one --thinking high"));
    fake.is_ready("acme/one");
    seconds(&mut app, 1);
    assert!(storage.entries()[WORK_KEY].contains(r#""session":"s-1""#));
    app.quit_request().unwrap();
    app.press("label:Quit").unwrap();
    assert!(app.quit());

    // The next run has it, and asks for what was said as its tab shows.
    let mut app = start_on(storage, fake.clone(), true);
    app.wait_for("text:/^Opening the conversation/").unwrap();
    assert!(fake.args().ends_with("--session-id s-1"));
    fake.is_ready("acme/one");
    let message = |role: &str, text: &str| {
        json!({
            "role": role, "timestamp": 1, "stopReason": "stop",
            "content": [{ "type": "text", "text": text }],
            "usage": { "input": 40, "output": 12, "cacheRead": 0, "cacheWrite": 0 },
        })
    };
    fake.says(json!({
        "type": "response", "id": "past", "success": true,
        "data": { "leafId": "b", "entries": [
            { "type": "message", "id": "a", "parentId": null,
              "message": message("user", "Hello there") },
            { "type": "message", "id": "b", "parentId": "a",
              "message": message("assistant", "Hi.") },
        ] },
    }));
    app.wait_for("text:Hi.").unwrap();
    // Both are told as of when they were, and not as of now.
    app.wait_for("label:/^Turn: 0.0s, \\d+ \\w+ 19\\d\\d, \\d\\d:\\d\\d, 40 in, 12 out$/")
        .unwrap();
    app.wait_for("text:/^\\d+ \\w+ 19\\d\\d, \\d\\d:\\d\\d$/")
        .unwrap();
}

#[test]
fn an_agent_that_is_gone_says_why_and_can_be_tried_again() {
    let (mut app, fake) = app(false);
    send(&mut app, &fake, AUDIO, "Go on");
    fake.is_gone(0, "It ran out of memory.");
    app.wait_for("text:It ran out of memory.").unwrap();
    app.press("label:Retry").unwrap();
    app.wait_until("another is started", Duration::from_secs(5), |_| {
        fake.started() == 2
    })
    .unwrap();
}

#[test]
fn what_works_with_more_access_than_was_chosen_since_is_said_to_until_it_ends() {
    let (mut app, fake) = app(false);
    let choose = |app: &mut Headless, permission: &str| {
        app.type_text("label:Message", "/permission").unwrap();
        app.press("label:Send").unwrap();
        app.press(&format!("text:{permission}")).unwrap();
        gone(app, "text:Accept edits");
    };
    app.press(&format!("label:{AUDIO}")).unwrap();
    choose(&mut app, "Full access");
    let prompt = send(&mut app, &fake, AUDIO, "Go on");
    // Before it one told its commands.
    let its = fake.started() - 1;
    choose(&mut app, "Ask first");
    let still = "text:What works here now still has full access, until it ends.";
    app.wait_for(still).unwrap();
    assert!(!fake.ended(its));
    fake.says(result(&prompt));
    gone(&mut app, still);
    assert!(fake.ended(its));
    // At rest there is nothing to say.
    choose(&mut app, "Full access");
    seconds(&mut app, 1);
    assert_eq!(count(&app, still), 0);
}
