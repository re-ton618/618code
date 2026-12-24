//! What Pi's tools are called with and what comes of it, as the app shows it
//! ([`Tool`]). Pi has seven; extensions and MCP servers bring more, which show
//! by their names.

use std::rc::Rc;

use nsh_core::prelude::SharedString;
use serde_json::Value;

use crate::agent::{Change, DiffLine, FileDiff, Tool};
use crate::omp::tools::{about, text, within};
pub(super) use crate::omp::{history::said, tools::output};

/// The call of tool `name` with `args` in `folder`, as it begins.
pub(super) fn begun(name: &str, args: &Value, folder: &str) -> Tool {
    let arg = |name: &str| text(&args[name]);
    let path = || within(folder, args["path"].as_str().unwrap_or("."));
    match name {
        "bash" | "powershell" => Tool::Command {
            line: arg("command"),
        },
        "read" | "ls" => Tool::Read {
            path: path(),
            lines: None,
        },
        "grep" | "find" => Tool::Search {
            query: arg("pattern"),
            path: path(),
            found: None,
        },
        "web_search" => Tool::Search {
            query: arg("query"),
            path: SharedString::default(),
            found: None,
        },
        "edit" => Tool::Edit(Rc::new([FileDiff::named(path())])),
        "write" => {
            let contents = args["content"].as_str().unwrap_or_default();
            Tool::Write(Rc::new([FileDiff::written(path(), contents)]))
        }
        _ => Tool::Other {
            name: name.to_owned().into(),
            about: about(args),
        },
    }
}

/// What is known of a call of tool `name` that succeeded from its `result`;
/// none where that is no more than before.
pub(super) fn known(name: &str, tool: &Tool, args: &Value, result: &Value) -> Option<Tool> {
    match tool {
        // A folder has no lines, nor has a picture.
        Tool::Read { path, .. } if name == "read" => {
            let mut parts = result["content"].as_array()?.iter();
            let shown = parts
                .all(|part| part["type"] == "text")
                .then(|| output(result))?;
            Some(Tool::Read {
                path: path.clone(),
                lines: Some(lines_read(&shown, args)?),
            })
        }
        // What the web has is told in as many ways as there are extensions.
        Tool::Search { query, path, .. } if name != "web_search" => Some(Tool::Search {
            query: query.clone(),
            path: path.clone(),
            found: Some(found(&output(result))),
        }),
        Tool::Edit(files) => {
            let lines = result["details"]["diff"].as_str()?.lines().map(diff_line);
            let path = files.first()?.path.clone();
            Some(Tool::Edit(Rc::new([FileDiff::new(path, lines.collect())])))
        }
        _ => None,
    }
}

/// The first and the last line that was read. Where that is not all of the
/// file, Pi says so in a paragraph of its own at the end.
fn lines_read(shown: &str, args: &Value) -> Option<(u32, u32)> {
    let first = args["offset"].as_u64().unwrap_or(1).max(1) as u32;
    let (read, notice) = match shown.rsplit_once("\n\n[") {
        Some((read, notice)) if notice.ends_with(']') && notice.contains("Use offset=") => {
            (read, notice)
        }
        _ => (shown, ""),
    };
    let next = notice.split_once("Use offset=").and_then(|(_, next)| {
        let next = next.split(|letter: char| !letter.is_ascii_digit()).next()?;
        next.parse::<u32>().ok()
    });
    let last = match next {
        Some(next) => next.saturating_sub(1),
        None => first + (read.lines().count() as u32).checked_sub(1)?,
    };
    (last >= first).then_some((first, last))
}

/// How many `grep` or `find` found, by what they print: a line for each, and
/// at the end what they left out. `grep` has the lines around a match too,
/// with other marks around their numbers.
fn found(printed: &str) -> u32 {
    if printed.starts_with("No matches found") || printed.starts_with("No files found") {
        return 0;
    }
    let printed = printed.split("\n\n[").next().unwrap_or_default();
    let is_match = |line: &&str| {
        let mut parts = line.splitn(3, ':').skip(1);
        parts.next().is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|of| of.is_ascii_digit())
        })
    };
    let matches = printed.lines().filter(is_match).count();
    let all = printed.lines().filter(|line| !line.is_empty()).count();
    // The paths of `find` have none.
    (if matches > 0 { matches } else { all }) as u32
}

/// A line of a diff as Pi writes it: `-12     old`, `+12     new`, ` 13 }`,
/// each number as wide as the widest.
fn diff_line(line: &str) -> DiffLine {
    let change = match line.as_bytes().first() {
        Some(b'+') => Change::Added,
        Some(b'-') => Change::Removed,
        _ => Change::Same,
    };
    let numbered = line.get(1..).and_then(|rest| {
        let rest = rest.trim_start();
        let (number, text) = rest.split_once(' ').unwrap_or((rest, ""));
        Some((number.parse().ok()?, text))
    });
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
