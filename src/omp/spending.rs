//! What a thread may spend: OMP warns and stops by itself (`--warn-cost`,
//! `--max-cost`), and counts all that a session and its subagents take.
//!
//! A process that goes on with a session begins from what the session's file
//! has of that, which is not what its subagents took: each of those has a file
//! of its own. A process is given up at rest and another goes on, so the limit
//! would move away with each. What they took is added up before, and the
//! process is given that much less.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use nsh_core::prelude::SharedString;
use serde::Deserialize;
use serde_json::{Value, json};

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

/// What the user is told in place of `why`, where that is the limit: OMP tells
/// of its own options, and of less than was taken.
fn plain(why: SharedString) -> SharedString {
    if why.contains(REACHED) {
        "The thread reached its spending limit.".into()
    } else {
        why
    }
}

/// Tells `event` of a thread with these limits. An end that is the limit's is
/// a stop, and so it is among what OMP keeps. `taken`, the message was sent to
/// the model at all; OMP keeps none that was not.
pub(super) fn told(event: Event, limits: Limits, taken: bool, tell: &mut impl FnMut(Event)) {
    let is_limit = |event: &Event| {
        let failed =
            matches!(event, Event::TurnEnded(TurnOutcome::Failed(why)) if why.contains(REACHED));
        failed && limits.stop.is_some()
    };
    match event {
        event if is_limit(&event) => {
            if !taken {
                tell(Event::NotTaken);
            }
            tell(Event::LimitReached);
            tell(Event::TurnEnded(TurnOutcome::Stopped));
        }
        Event::Side(of) if is_limit(&of) => {
            tell(Event::LimitReached);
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

/// What the subagents of `session` took, in dollars, those of subagents too.
/// It reads all their files in `sessions`.
pub(super) fn of_subagents(sessions: &Path, session: &str) -> f64 {
    let ends = format!("_{session}");
    let folders = fs::read_dir(sessions).into_iter().flatten().flatten();
    let kept = folders.filter_map(|folder| fs::read_dir(folder.path()).ok());
    let own = kept.flatten().flatten().map(|entry| entry.path());
    let own = own.filter(|path| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| name.ends_with(&ends))
    });
    own.map(|folder| in_folder(&folder)).sum()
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
    let Ok(file) = File::open(path) else {
        return 0.0;
    };
    let mut file = BufReader::new(file);
    let (mut line, mut spent) = (Vec::new(), 0.0);
    loop {
        line.clear();
        if !matches!(file.read_until(b'\n', &mut line), Ok(1..)) {
            return spent;
        }
        // One that cannot be read took nothing that is known.
        if let Ok(Entry { message, usage }) = serde_json::from_slice(&line) {
            let usage = usage.or(message.and_then(|of| of.usage));
            spent += usage.and_then(|of| of.cost).map_or(0.0, |cost| cost.total);
        }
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
