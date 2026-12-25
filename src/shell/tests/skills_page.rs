//! The page of skills and MCP servers.

use serde_json::{Value, json};

use super::*;
use crate::omp::process::Line;

fn server(name: &str, here: bool) -> Value {
    json!({
        "kind": "server", "name": name, "about": "", "path": "/home/me/.omp/agent/mcp.json",
        "level": "all", "by": "", "all": true, "here": here, "why": "", "removable": true,
        "runs": ["npx", "one"], "address": "", "env": ["TOKEN"], "headers": [],
    })
}

fn told(items: &[Value]) -> Value {
    json!({ "type": "skills", "items": items, "problems": [] })
}

/// What OMP was asked for last, once there is something.
fn asked(app: &mut Headless, fake: &Fake) -> Value {
    for _ in 0..200 {
        app.run_for(Duration::from_millis(20)).unwrap();
        if fake.started() > 0
            && fake.args().starts_with("models")
            && let [Line::Json(request)] = &fake.told()[..]
        {
            return request.clone();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("OMP was asked for nothing");
}

/// The page, with one server on it.
fn page() -> (Headless, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Skills & MCP").unwrap();
    assert_eq!(asked(&mut app, &fake)["do"], "list");
    fake.says(told(&[server("one", true)]));
    app.wait_for("text:one").unwrap();
    (app, fake)
}

#[test]
fn a_switch_says_which_folders_it_is_for_and_shows_what_omp_made_of_it() {
    let (mut app, fake) = page();
    app.press("label:one in this folder: on").unwrap();
    let turn = asked(&mut app, &fake);
    assert_eq!(
        (&turn["do"], &turn["scope"]),
        (&json!("turn"), &json!("folder"))
    );
    assert_eq!(turn["on"], false);
    assert!(turn["folder"].as_str().unwrap().starts_with("/nowhere/"));
    // Nothing is taken for done before it is.
    assert_eq!(count(&app, "label:one in this folder: on"), 1);
    fake.says(told(&[server("one", false)]));
    app.wait_for("label:one in this folder: off").unwrap();
    app.press("label:one in all folders: on").unwrap();
    assert_eq!(asked(&mut app, &fake)["scope"], "all");
}

#[test]
fn a_server_is_added_only_once_the_user_saw_what_will_run() {
    let (mut app, fake) = page();
    let before = fake.started();
    app.type_text("label:Name of the server", "two").unwrap();
    app.type_text("label:Command of the server", "npx two")
        .unwrap();
    app.type_text("label:Name", "TOKEN").unwrap();
    app.type_text("label:Value", "hush-hush").unwrap();
    app.press("label:Continue").unwrap();
    app.wait_for("text:npx two").unwrap();
    assert!(!app.shows("hush-hush"));
    seconds(&mut app, 2);
    assert_eq!(fake.started(), before);

    // What was typed is still there for who goes back.
    app.press("label:Back").unwrap();
    app.wait_for("label:Continue").unwrap();
    app.press("label:Continue").unwrap();
    app.press("label:Add and check").unwrap();
    let add = asked(&mut app, &fake);
    assert_eq!(add["server"]["command"], "npx");
    assert_eq!(add["server"]["env"], json!({ "TOKEN": "hush-hush" }));
    fake.says(told(&[server("one", true), server("two", true)]));
    let check = asked(&mut app, &fake);
    assert_eq!(
        (&check["do"], &check["name"]),
        (&json!("check"), &json!("two"))
    );
    fake.says(json!({ "type": "skills", "checked": { "tools": 3 } }));
    app.wait_for("text:3 tools").unwrap();
    let typed = app.screen().input_text("label:Name of the server").unwrap();
    assert_eq!(typed.unwrap_or_default(), "");
}

#[test]
fn a_server_goes_with_the_second_press() {
    let (mut app, fake) = page();
    let before = fake.started();
    app.press("label:Remove one").unwrap();
    app.wait_for("text:Remove?").unwrap();
    seconds(&mut app, 1);
    assert_eq!(fake.started(), before);
    app.press("label:Remove one").unwrap();
    assert_eq!(asked(&mut app, &fake)["do"], "remove");
    fake.says(told(&[]));
    gone(&mut app, "text:one");
}
