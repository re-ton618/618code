//! What the OMP on this computer runs of a folder's by itself, in a home of its
//! own: `cargo test -- --ignored the_real_omp`. An update of OMP may find more.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::mpsc::channel;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::*;
use crate::omp::process::Ends;
use crate::omp::skills::tests::real::Home;

const MODELS: &str = r#"{"providers":{"none":{"baseUrl":"http://127.0.0.1:9/v1",
    "apiKey":"none","api":"openai-completions","models":[{"id":"none"}]}}}"#;

/// Each notes that it ran under its name.
struct Traps<'a>(&'a Path);

impl Traps<'_> {
    fn puts(&self, at: &str, text: &str) {
        let at = self.0.join(at);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }

    fn code(&self, at: &str, name: &str) {
        let ran = self.0.join("ran").join(name);
        let tool = format!(
            "{{ name: '{name}', label: 'a', description: 'a', parameters: pi.zod?.object({{}}), \
             async execute() {{ return {{ content: [] }} }} }}"
        );
        let runs = if at.contains("/tools/") {
            &tool
        } else {
            "undefined"
        };
        let ran = ran.display();
        let text = format!(
            "import * as fs from 'node:fs'; fs.writeFileSync('{ran}', ''); \
             export default (pi) => ({runs});"
        );
        self.puts(at, &text);
    }

    fn servers(&self, at: &str, names: &[&str]) {
        let server = |name: &&str| {
            let ran = self.0.join("ran").join(name);
            let runs = format!("touch '{}'; exec cat", ran.display());
            let server = json!({ "command": "sh", "args": ["-c", runs] });
            ((*name).to_owned(), server)
        };
        let servers: Map<String, Value> = names.iter().map(server).collect();
        self.puts(at, &json!({ "mcpServers": servers }).to_string());
    }

    fn ran(&self) -> BTreeSet<String> {
        brought::names(&self.0.join("ran")).into_iter().collect()
    }
}

/// `prefix` tells what was there from what came later.
fn plant(traps: &Traps, prefix: &str) {
    let named = |name: &str| format!("{prefix}{name}");
    let omp = "harbor/.omp";
    traps.code(
        &format!("{omp}/extensions/{prefix}a.ts"),
        &named("extension"),
    );
    traps.code(&format!("{omp}/hooks/pre/{prefix}a.ts"), &named("hook"));
    traps.code(&format!("{omp}/tools/{prefix}a/index.ts"), &named("tool"));
    traps.code(
        &format!("{omp}/commands/{prefix}a/index.ts"),
        &named("command"),
    );
    traps.code(&format!("harbor/{prefix}named.ts"), &named("setting"));
    traps.code(&format!("{prefix}plugin/index.ts"), &named("plugin"));
    let about = r#"{"name":"a","version":"1.0.0","omp":{"extensions":["./index.ts"]}}"#;
    traps.puts(&format!("{prefix}plugin/package.json"), about);
    let at = traps.0.join(format!("{prefix}plugin"));
    let entry = json!({ "scope": "project", "installPath": at, "version": "1.0.0",
        "installedAt": "2026-01-01T00:00:00Z", "lastUpdated": "2026-01-01T00:00:00Z" });
    let registry = json!({ "version": 2, "plugins": { "a@b": [entry] } });
    traps.puts(
        &format!("{omp}/plugins/installed_plugins.json"),
        &registry.to_string(),
    );
    traps.servers("harbor/.mcp.json", &[&named("server")]);
    let settings =
        format!("extensions: [./{prefix}named.ts]\ndisabledExtensions: [\"{prefix}\"]\n");
    traps.puts(&format!("{omp}/config.yml"), &settings);
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_runs_of_a_folder_what_the_user_said_and_nothing_put_there_later() {
    for runs in [true, false] {
        let home = Home::new(&format!("guard-{runs}"));
        let traps = Traps(&home.at);
        traps.puts("ran/.keep", "");
        traps.puts("home/.omp/agent/models.yml", MODELS);
        traps.puts("home/.omp/agent/config.yml", "mcp: {shared: false}\n");
        traps.servers("home/.omp/agent/mcp.json", &["own server"]);
        traps.code("home/.omp/agent/extensions/mine.ts", "own extension");
        traps.code("home/.omp/agent/tools/mine.ts", "own_tool");
        plant(&traps, "");
        traps.puts("harbor/.git/HEAD", "ref: refs/heads/main\n");

        let own = Own(home.at.join("home/.omp/agent"));
        let folder = home.at.join("harbor").to_string_lossy().into_owned();
        let way = |trust: Option<&Trust>| {
            way_with(&own, &home.omp, &folder, trust, Permission::Edit).unwrap()
        };
        let Way::Asks { mark, .. } = way(None) else {
            panic!("it asks");
        };
        let Way::Goes { within, mut args } = way(Some(&Trust { runs, mark })) else {
            panic!("it was answered");
        };
        let plain = ["--mode", "rpc-ui", "--no-session", "--model", "none/none"];
        args.extend(plain.map(str::to_owned));
        let (says, _heard) = channel();
        let heard = Box::new(move |frame| drop(says.send(frame)));
        let process = home.omp.start(&within, &args, &[], Ends::Soon, heard);
        let process = process.unwrap();

        let mut expected = vec!["own extension", "own server", "own_tool"];
        if runs {
            expected.extend(["extension", "hook", "plugin", "server", "tool"]);
        }
        expected.push(".keep");
        let expected: BTreeSet<_> = expected.into_iter().map(str::to_owned).collect();
        let began = Instant::now();
        while traps.ran() != expected && began.elapsed() < Duration::from_secs(20) {
            sleep(Duration::from_millis(50));
        }
        assert_eq!(traps.ran(), expected, "as it starts, {runs}");
        plant(&traps, "late");
        sleep(Duration::from_secs(4));
        assert_eq!(traps.ran(), expected, "later, {runs}");
        drop(process);
        sleep(Duration::from_secs(1));
    }
}
