#[cfg(unix)]
pub(in crate::omp) mod real;

use super::*;
use crate::model::voice::engines::Secret;

/// As OMP 19.8.14 told it, with a home and folders of the test's own.
const TOLD: &str = r#"{"type":"skills","items":[
    {"kind":"skill","name":"reef","about":"Knows the reef.",
     "path":"/harbor/.claude/skills/reef/SKILL.md","level":"folder","by":"Claude Code",
     "all":null,"here":true,"why":"","removable":false},
    {"kind":"server","name":"depths","about":"","path":"/home/.omp/agent/mcp.json","level":"all",
     "by":"","all":true,"here":true,"why":"","removable":true,
     "runs":["python3","/server.py","--api-key","•••"],"address":"","env":["HARBOR_KEY"],
     "headers":[]},
    {"kind":"server","name":"zed","about":"","path":"/home/.omp/agent/mcp.json","level":"all",
     "by":"","all":false,"here":false,"why":"all","removable":true,"runs":[],
     "address":"https://x.example/mcp?•••","env":[],"headers":["Authorization"]}],
    "problems":["[OMP] It is odd"]}"#;

#[test]
fn what_omp_tells_is_read_with_the_names_of_what_a_server_is_given() {
    let Told::Items(items, problems) = read(&serde_json::from_str(TOLD).unwrap()).unwrap() else {
        panic!("it is a list");
    };
    let [reef, depths, zed] = &items[..] else {
        panic!("three are told: {items:?}");
    };
    assert_eq!((reef.level, reef.everywhere), (Scope::Folder, None));
    assert_eq!((reef.by.as_str(), reef.goes.clone()), ("Claude Code", None));
    assert_eq!(
        depths.reached,
        "python3 /server.py --api-key \u{2022}\u{2022}\u{2022}"
    );
    assert_eq!(depths.given, ["HARBOR_KEY"]);
    assert_eq!((zed.everywhere, &zed.why), (Some(false), &Why::OffForAll));
    assert_eq!(problems, ["[OMP] It is odd"]);
    let failed = json!({ "type": "skills", "checked": { "failed": "no" } });
    let failed = read(&failed).unwrap();
    assert_eq!(failed, Told::Checked(Check::Failed("no".into())));
    let refused = json!({ "type": "skills", "error": "It is there already." });
    assert_eq!(read(&refused), Err("It is there already.".to_owned()));
}

fn new_server(name: &str, how: How, given: &[(&str, &str)]) -> Ask {
    let given = given
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Secret::any(value)))
        .collect();
    let name = name.to_owned();
    Ask::AddServer {
        server: NewServer { name, how, given },
        scope: Scope::Folder,
        project: None,
    }
}

#[test]
fn a_server_is_given_its_environment_or_its_headers_and_nothing_tells_them() {
    let words = ["npx", "-y", "a b"].map(str::to_owned).into();
    let local = new_server("one", How::Command(words), &[("TOKEN", "hush")]);
    assert_eq!(
        request(Some("/harbor"), &local),
        json!({
            "do": "addServer", "name": "one", "scope": "folder", "folder": "/harbor",
            "server": {
                "type": "stdio", "command": "npx", "args": ["-y", "a b"], "env": { "TOKEN": "hush" },
            },
        })
    );
    let address = How::Address("https://x.example/mcp".to_owned());
    let remote = new_server("two", address, &[("Authorization", "Bearer hush")]);
    assert_eq!(
        request(None, &remote)["server"],
        json!({
            "type": "http", "url": "https://x.example/mcp",
            "headers": { "Authorization": "Bearer hush" },
        })
    );
    assert!(!format!("{local:?}{remote:?}").contains("hush"));
}
