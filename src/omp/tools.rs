//! What OMP's tools are called with and what comes of it, as the app shows
//! it ([`Tool`]).

use std::rc::Rc;

use nsh_core::prelude::SharedString;
use serde_json::Value;

use crate::agent::{Change, DiffLine, FileDiff, PlanStep, StepState, Tool};

/// The tools that show as something else than a call: the plan, and a
/// question.
const PLAN: &str = "todo";
const ASK: &str = "ask";

/// The call of tool `name` with `args` in `folder`, as it begins; none for
/// one that shows as something else.
pub(super) fn begun(name: &str, args: &Value, folder: &str) -> Option<Tool> {
    let arg = |name: &str| text(&args[name]);
    let path = || within(folder, args["path"].as_str().unwrap_or("."));
    Some(match name {
        PLAN | ASK => return None,
        "bash" => Tool::Command {
            line: arg("command"),
        },
        "read" => Tool::Read {
            path: path(),
            lines: None,
        },
        "grep" | "ast_grep" => Tool::Search {
            query: arg("pattern"),
            path: path(),
            found: None,
        },
        "glob" => Tool::Search {
            query: path(),
            path: SharedString::default(),
            found: None,
        },
        "find" | "web_search" => Tool::Search {
            query: arg("query"),
            path: SharedString::default(),
            found: None,
        },
        "edit" => Tool::Edit(edited(args, folder).map(FileDiff::named).collect()),
        // One to an address, as `agent://Reader`, is no file: it shows as a
        // call of its own.
        "write" if !path().contains("://") => {
            let contents = args["content"].as_str().unwrap_or_default();
            Tool::Write(Rc::new([FileDiff::written(path(), contents)]))
        }
        _ => Tool::Other {
            name: name.to_owned().into(),
            about: about(args),
        },
    })
}

/// The files an edit is of, which each of its formats names another way.
fn edited(args: &Value, folder: &str) -> impl Iterator<Item = SharedString> {
    let named = args["path"].as_str();
    let patch = args["input"].as_str().unwrap_or_default();
    let in_patch = patch.lines().filter_map(|line| {
        let head = line.trim_start_matches(['@', '\u{200b}']);
        if head.len() < line.len() {
            return head.strip_prefix(":open ");
        }
        ["Update", "Add", "Delete"]
            .iter()
            .find_map(|what| line.strip_prefix(&format!("*** {what} File: ")))
            .or_else(|| {
                line.strip_prefix('[')?
                    .split_once('#')
                    .map(|(path, _)| path)
            })
    });
    named
        .into_iter()
        .chain(in_patch)
        .map(|path| within(folder, path.trim().trim_matches('"')))
        .collect::<Vec<_>>()
        .into_iter()
}

/// What a call is about: the tasks it hands out, a line each, or the first
/// thing in `args` that says so.
pub(crate) fn about(args: &Value) -> SharedString {
    const TELLING: [&str; 8] = [
        "title", "query", "action", "op", "name", "url", "path", "file",
    ];
    if let Some(tasks) = args["tasks"].as_array() {
        let tasks = tasks.iter().filter_map(|task| task["task"].as_str());
        return tasks.map(one_line).collect::<Vec<_>>().join("\n").into();
    }
    let named = TELLING.iter().find_map(|name| args[*name].as_str());
    one_line(named.unwrap_or_default()).into()
}

/// What is known of a call from the `details` of its result, or of what it
/// tells while it runs; none where that is no more than before.
pub(super) fn known(tool: &Tool, details: &Value, folder: &str) -> Option<Tool> {
    match tool {
        Tool::Read { path, .. } => {
            let shown = &details["displayContent"];
            let count = shown["text"].as_str()?.lines().count() as u32;
            let first = shown["startLine"].as_u64()? as u32;
            Some(Tool::Read {
                path: path.clone(),
                lines: (count > 0).then(|| (first, first + count - 1)),
            })
        }
        Tool::Search { query, path, .. } => {
            let count = details["matchCount"]
                .as_u64()
                .or_else(|| details["fileCount"].as_u64())?;
            Some(Tool::Search {
                query: query.clone(),
                path: path.clone(),
                found: Some(count as u32),
            })
        }
        Tool::Edit(_) => {
            let several = details["files"]
                .as_array()
                .or_else(|| details["perFileResults"].as_array());
            let files: Rc<[FileDiff]> = match several {
                Some(files) => files.iter().filter_map(|of| changed(of, folder)).collect(),
                None => changed(details, folder).into_iter().collect(),
            };
            (!files.is_empty()).then_some(Tool::Edit(files))
        }
        Tool::Command { .. } | Tool::Write(_) | Tool::Other { .. } | Tool::Brought(_) => None,
    }
}

fn changed(file: &Value, folder: &str) -> Option<FileDiff> {
    let path = within(folder, file["path"].as_str()?);
    let lines = file["diff"].as_str()?.lines().map(diff_line).collect();
    Some(FileDiff::new(path, lines))
}

/// A line of a diff as OMP writes it: `-2|    old`, `+2|    new`, ` 3|}`.
fn diff_line(line: &str) -> DiffLine {
    let change = match line.as_bytes().first() {
        Some(b'+') => Change::Added,
        Some(b'-') => Change::Removed,
        _ => Change::Same,
    };
    let numbered = line
        .get(1..)
        .and_then(|rest| rest.split_once('|'))
        .and_then(|(number, text)| Some((number.trim().parse().ok()?, text)));
    // What is no line of the file stands for those left out.
    let (change, number, text) = match numbered {
        Some((number, text)) => (change, number, text),
        None => (Change::Same, 0, line.trim()),
    };
    DiffLine {
        change,
        number,
        text: text.to_owned().into(),
    }
}

/// What a result says, as a person would read it.
pub(crate) fn output(result: &Value) -> String {
    if let Some(shown) = result["details"]["displayContent"]["text"].as_str() {
        return shown.to_owned();
    }
    let parts = result["content"].as_array().into_iter().flatten();
    let texts: Vec<&str> = parts.filter_map(|part| part["text"].as_str()).collect();
    texts.join("\n")
}

/// The plan that `phases` are, but for what was given up.
pub(super) fn plan(phases: &Value) -> Option<Vec<PlanStep>> {
    let tasks = phases
        .as_array()?
        .iter()
        .filter_map(|phase| phase["tasks"].as_array())
        .flatten();
    let steps: Vec<PlanStep> = tasks
        .filter_map(|task| {
            let state = match task["status"].as_str()? {
                "in_progress" => StepState::Doing,
                "completed" => StepState::Done,
                "abandoned" => return None,
                _ => StepState::Waiting,
            };
            Some(PlanStep {
                text: text(&task["content"]),
                state,
            })
        })
        .collect();
    (!steps.is_empty()).then_some(steps)
}

/// `path` as it is from `folder`, where it is in it.
pub(crate) fn within(folder: &str, path: &str) -> SharedString {
    // Windows has two ways to write a path and hardly minds how large the letters
    // are, so an agent may tell of the folder in other words than the app does.
    #[cfg(windows)]
    {
        let is = |of: &str| of.replace('\\', "/").to_ascii_lowercase();
        let rest = path.get(folder.len()..).filter(|_| {
            let begins = path.get(..folder.len());
            begins.is_some_and(|begins| is(begins) == is(folder))
        });
        let rest = rest.and_then(|rest| rest.strip_prefix(['/', '\\']));
        let rest = rest.filter(|rest| !rest.is_empty());
        let relative = |path: &str| !std::path::Path::new(path).is_absolute();
        rest.or(Some(path).filter(|path| relative(path) && !path.contains("://")))
            .map_or_else(|| path.to_owned(), |rest| rest.replace('\\', "/"))
            .into()
    }
    #[cfg(not(windows))]
    path.strip_prefix(folder)
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(path)
        .to_owned()
        .into()
}

pub(crate) fn text(value: &Value) -> SharedString {
    value.as_str().unwrap_or_default().to_owned().into()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FOLDER: &str = "/home/me/app";

    #[test]
    fn a_message_to_an_agent_is_no_file() {
        let write = |path| begun("write", &json!({ "path": path, "content": "Go" }), FOLDER);
        assert_eq!(write("notes.md").unwrap().files().len(), 1);
        let Some(Tool::Other { name, about }) = write("agent://Reader") else {
            panic!("it is a call");
        };
        assert_eq!((name.as_str(), about.as_str()), ("write", "agent://Reader"));
    }

    #[test]
    fn an_edit_names_its_files_and_then_has_their_lines() {
        let open = format!("{}:open", "@@");
        for args in [
            json!({ "input": format!("{open} src/a.rs\n{open} /home/me/app/b.rs\n") }),
            json!({ "input": "*** Begin Patch\n[src/a.rs#1A2B]\nPUT 1.=1:\n+x\n[b.rs#3C4D]\n" }),
            json!({ "input": "*** Update File: src/a.rs\n*** Add File: b.rs\n" }),
        ] {
            let Some(Tool::Edit(files)) = begun("edit", &args, FOLDER) else {
                panic!("it edits");
            };
            let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
            assert_eq!(paths, ["src/a.rs", "b.rs"], "{args}");
        }

        let tool = begun("edit", &json!({ "path": "main.rs" }), FOLDER).unwrap();
        let details = json!({
            "path": "/home/me/app/main.rs",
            "diff": " 1|fn main() {\n-2|    a();\n+2|    b(\"|\");\n ...\n 9|}",
        });
        let known = known(&tool, &details, FOLDER).unwrap();
        let [file] = known.files() else {
            panic!("one file");
        };
        assert_eq!(file.path.as_str(), "main.rs");
        assert_eq!((file.added, file.removed), (1, 1));
        let lines: Vec<_> = file
            .lines
            .iter()
            .map(|line| (line.change, line.number, line.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (Change::Same, 1, "fn main() {"),
                (Change::Removed, 2, "    a();"),
                (Change::Added, 2, "    b(\"|\");"),
                (Change::Same, 0, "..."),
                (Change::Same, 9, "}"),
            ]
        );
    }

    #[test]
    fn a_result_tells_what_was_read_and_how_much_was_found() {
        let read = begun("read", &json!({ "path": "a.rs:3-4" }), FOLDER).unwrap();
        let details = json!({ "displayContent": { "text": "x\ny", "startLine": 3 } });
        assert_eq!(
            known(&read, &details, FOLDER),
            Some(Tool::Read {
                path: "a.rs:3-4".into(),
                lines: Some((3, 4))
            })
        );
        // A folder has no lines.
        assert_eq!(known(&read, &json!({}), FOLDER), None);

        let grep = begun("grep", &json!({ "pattern": "x" }), FOLDER).unwrap();
        let known = known(&grep, &json!({ "matchCount": 2, "fileCount": 1 }), FOLDER);
        assert!(matches!(known, Some(Tool::Search { found: Some(2), .. })));
    }

    #[test]
    fn a_call_says_what_it_is_about() {
        let about = |args| match begun("any", &args, FOLDER) {
            Some(Tool::Other { about, .. }) => about.to_string(),
            other => panic!("any other tool, not {other:?}"),
        };
        let tasks = json!({ "tasks": [{ "task": "Count\n the lines" }, { "task": "Sum up" }] });
        assert_eq!(about(tasks), "Count the lines\nSum up");
        assert_eq!(about(json!({ "code": "2+2", "title": "Add" })), "Add");
        assert_eq!(about(json!({})), "");
    }

    #[test]
    fn a_plan_leaves_out_what_was_given_up() {
        let task = |content, status| json!({ "content": content, "status": status });
        let phases = json!([
            { "name": "A", "tasks": [task("one", "completed"), task("two", "abandoned")] },
            { "name": "B", "tasks": [task("three", "in_progress"), task("four", "pending")] },
        ]);
        let steps = plan(&phases).unwrap();
        let steps: Vec<_> = steps
            .iter()
            .map(|step| (step.text.as_str(), step.state))
            .collect();
        assert_eq!(
            steps,
            [
                ("one", StepState::Done),
                ("three", StepState::Doing),
                ("four", StepState::Waiting)
            ]
        );
        assert_eq!(plan(&json!([])), None);
    }
}
