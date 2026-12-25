//! What a thread may spend: OMP warns and stops by itself (`--warn-cost`,
//! `--max-cost`), and counts all that a session and its subagents take.
//!
//! A process that goes on with a session begins from what the session's file
//! has of that, which is not what its subagents took: each of those has a file
//! of its own. A process is given up at rest and another goes on, so the limit
//! would move away with each. What they took is added up before, and the
//! process is given that much less. One that ran inside a step of its thread is
//! in the session's file too, with the result of that step.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use nsh_core::prelude::SharedString;
use serde::Deserialize;
use serde_json::{Value, json};

use super::Link;
use crate::agent::{Event, Limits, News, TurnOutcome};

/// What a notice about it is from.
const SOURCE: &str = "cost-gate";
/// How OMP says that it sent no more; it has a code only where a message ends.
const REACHED: &str = "Cost cap reached";
/// The least that is a limit to OMP, for one that is used up.
const NOTHING: f64 = 0.000_001;

/// What was found out for a process that is to begin, as if it said so: it
/// comes the way that takes.
const FOUND: &str = "618code_spent";

pub(super) fn found(spent: f64) -> Value {
    json!({ "type": FOUND, "spent": spent })
}

pub(super) fn spent(said: &Value) -> Option<f64> {
    (said["type"] == FOUND).then(|| said["spent"].as_f64().unwrap_or_default())
}

/// What a process is started with, where its session's subagents took `spent`
/// before.
pub(super) fn args(limits: Limits, spent: f64) -> Vec<String> {
    let left = |of: f64| format!("{:.6}", (of - spent).max(NOTHING));
    let warn = limits.warn.map(|of| ["--warn-cost".to_owned(), left(of)]);
    let stop = limits.stop.map(|of| ["--max-cost".to_owned(), left(of)]);
    warn.into_iter().chain(stop).flatten().collect()
}

/// Whether the notice says that the thread took as much as is to be told.
pub(super) fn warns(notice: &Value) -> bool {
    notice["source"] == SOURCE && notice["level"] == "warning"
}

/// Whether it says that nothing more is sent, as the thread took all it may.
pub(super) fn stops(notice: &Value) -> bool {
    notice["source"] == SOURCE && notice["level"] == "error"
}

/// What the user is told in place of `why`, where that is the limit: OMP tells
/// of its own options, and of less than was taken.
fn plain(why: SharedString) -> SharedString {
    if why.contains(REACHED) {
        "The thread reached its spending limit.".into()
    } else {
        why
    }
}

/// What is to be known of a process for what it says of its limits.
#[derive(Clone, Copy)]
pub(super) struct Of {
    limits: Limits,
    /// What was taken off them.
    before: f64,
    /// The last message was sent to the model at all. OMP keeps none that was
    /// not.
    taken: bool,
}

impl Link {
    pub(super) fn spending(&self) -> Of {
        Of {
            limits: self.setup.limits,
            before: self.spent_before,
            taken: self.taken,
        }
    }
}

/// What the thread took, as OMP says where the limit is reached.
fn spent_in(why: &str, before: f64) -> Option<f64> {
    let (_, amount) = why.split_once("spent $")?;
    let amount = amount.split(' ').next()?.replace(',', "");
    Some(amount.parse::<f64>().ok()? + before)
}

/// Tells `event` of a thread with such a process. An end that is the limit's is
/// a stop, and so it is among what OMP keeps.
pub(super) fn told(event: Event, of: Of, tell: &mut impl FnMut(Event)) {
    let Of {
        limits,
        before,
        taken,
    } = of;
    let reached = |event: &Event| match event {
        Event::TurnEnded(TurnOutcome::Failed(why))
            if limits.stop.is_some() && why.contains(REACHED) =>
        {
            let spent = spent_in(why, before);
            Some(Event::LimitReached { spent })
        }
        _ => None,
    };
    if let Some(reached) = reached(&event) {
        if taken {
            tell(reached);
            tell(Event::TurnEnded(TurnOutcome::Stopped));
        } else {
            tell(Event::NotTaken);
            tell(reached);
        }
        return;
    }
    match event {
        Event::Side(of) => {
            if let Some(reached) = reached(&of) {
                tell(Event::Side(Box::new(reached)));
            }
            tell(Event::Side(Box::new(plainly(*of))));
        }
        Event::Subagent {
            name,
            news: News::Did(event),
        } => tell(Event::Subagent {
            name,
            news: News::Did(Box::new(plainly(*event))),
        }),
        event => tell(event),
    }
}

/// The same event, in words for the user where it is the limit's.
pub(super) fn plainly(event: Event) -> Event {
    match event {
        Event::TurnEnded(TurnOutcome::Failed(why)) => {
            Event::TurnEnded(TurnOutcome::Failed(plain(why)))
        }
        event => event,
    }
}

/// What the subagents of `session` took and its own file has not, in dollars,
/// those of subagents too. It reads all their files in `sessions`, and that one.
pub(super) fn of_subagents(sessions: &Path, session: &str) -> f64 {
    let folder = format!("_{session}");
    let file = format!("{folder}.jsonl");
    let projects = fs::read_dir(sessions).into_iter().flatten().flatten();
    let kept = projects.filter_map(|project| fs::read_dir(project.path()).ok());
    let spent = kept.flatten().flatten().map(|entry| {
        let name = entry.file_name();
        match name.to_str() {
            Some(name) if name.ends_with(&folder) => in_folder(&entry.path()),
            Some(name) if name.ends_with(&file) => -inside(&entry.path()),
            _ => 0.0,
        }
    });
    spent.sum::<f64>().max(0.0)
}

/// What of a session's own file its subagents took.
fn inside(path: &Path) -> f64 {
    let mut spent = 0.0;
    each_line(path, |line| {
        if !std::str::from_utf8(line).is_ok_and(|line| line.contains(r#""task""#)) {
            return;
        }
        let entry: Value = serde_json::from_slice(line).unwrap_or_default();
        let message = &entry["message"];
        if message["role"] == "toolResult" && message["toolName"] == "task" {
            let cost = &message["details"]["usage"]["cost"]["total"];
            spent += cost.as_f64().unwrap_or_default();
        }
    });
    spent
}

fn in_folder(folder: &Path) -> f64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let spent = entries.map(|entry| {
        let path: PathBuf = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => in_folder(&path),
            Ok(_) if path.extension().is_some_and(|is| is == "jsonl") => in_file(&path),
            _ => 0.0,
        }
    });
    spent.sum()
}

/// An entry of a file: an answer, or what was asked beside the conversation.
#[derive(Deserialize)]
struct Entry {
    message: Option<Answer>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Answer {
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    cost: Option<Cost>,
}

#[derive(Deserialize)]
struct Cost {
    #[serde(default)]
    total: f64,
}

fn in_file(path: &Path) -> f64 {
    let mut spent = 0.0;
    each_line(path, |line| {
        // One that cannot be read took nothing that is known.
        if let Ok(Entry { message, usage }) = serde_json::from_slice(line) {
            let usage = usage.or(message.and_then(|of| of.usage));
            spent += usage.and_then(|of| of.cost).map_or(0.0, |cost| cost.total);
        }
    });
    spent
}

fn each_line(path: &Path, mut read: impl FnMut(&[u8])) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let mut file = BufReader::new(file);
    let mut line = Vec::new();
    while matches!(file.read_until(b'\n', &mut line), Ok(1..)) {
        read(&line);
        line.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn what_subagents_took_is_added_up_and_nothing_of_another_session() {
        let answer =
            r#"{"type":"message","message":{"role":"assistant","usage":{"cost":{"total":0.25}}}}"#;
        let title = r#"{"type":"model_usage","usage":{"cost":{"total":0.5}}}"#;
        let lines = format!("{answer}\n{{\"type\":\"custom\"}}\nnot whole\n{title}\n");
        let files = [
            "-app/2026_one/Essay.jsonl",
            "-app/2026_one/Deeper/Other.jsonl",
            "-app/2026_one/Essay.md",
            "-app/2026_one.jsonl",
            "-app/2026_other/Essay.jsonl",
        ];
        let sessions = Folder::new("spending", &files.map(|file| (file, &lines[..])));
        assert_eq!(of_subagents(&sessions, "one"), 1.5);
        assert_eq!(of_subagents(&sessions, "none"), 0.0);
    }

    #[test]
    fn what_a_session_has_of_its_subagents_counts_once() {
        let spent = |total: f64| {
            format!(
                r#"{{"type":"message","message":{{"role":"assistant","usage":{{"cost":{{"total":{total}}}}}}}}}"#
            )
        };
        let result = |tool: &str, total: f64| {
            format!(
                r#"{{"type":"message","message":{{"role":"toolResult","toolName":"{tool}","details":{{"usage":{{"cost":{{"total":{total}}}}}}}}}}}"#
            )
        };
        let own = [spent(4.0), result("task", 0.25), result("other", 9.0)].join("\n");
        let sessions = Folder::new(
            "spending-inside",
            &[
                ("-app/2026_one.jsonl", &own),
                ("-app/2026_one/Inside.jsonl", &spent(0.25)),
                ("-app/2026_one/Behind.jsonl", &spent(0.5)),
            ],
        );
        assert_eq!(of_subagents(&sessions, "one"), 0.5);
    }

    #[test]
    fn a_limit_is_less_by_what_was_taken_and_never_none() {
        let limits = Limits {
            warn: Some(1.0),
            stop: Some(5.0),
        };
        let given = args(limits, 1.5);
        assert_eq!(given, ["--warn-cost", "0.000001", "--max-cost", "3.500000"]);
        assert!(args(Limits::default(), 1.5).is_empty());
    }
}
