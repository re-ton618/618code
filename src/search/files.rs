//! The files that an agent keeps its conversations in, as OMP and Pi both do:
//! one for each session, called by when that began and by its id, with an entry
//! in a line that names the one before it. They are only read.
//!
//! What of one is a message of the user's or the agent's is what the
//! conversation shows: the agent's own reading of its past tells. Most of a
//! file is what tools printed, which is no message: those lines are not taken
//! apart.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Keeper, Said};
use crate::agent::{Event, Millis, Past};
use crate::markdown;
use crate::model::find;

const ENDING: &str = ".jsonl";

/// What differs from agent to agent.
pub(crate) struct Kind {
    /// Whether something may be said in an entry of this type, with a message
    /// of this role, which is all of this line.
    pub(crate) has_words: fn(&str, Option<&str>, &str) -> bool,
    /// What `{ entries, leafId }` tells of, in the time of an app that started
    /// then.
    pub(crate) past: fn(&Value, Millis) -> Vec<Past>,
}

pub(crate) struct Files {
    /// Has a folder for each that the agent was run in, with the files in it,
    /// or the files themselves.
    folder: PathBuf,
    kind: Kind,
    /// When the app started, in milliseconds of the system's clock.
    epoch: Millis,
}

impl Files {
    pub(crate) fn new(folder: PathBuf, kind: Kind, epoch: Millis) -> Self {
        Self {
            folder,
            kind,
            epoch,
        }
    }

    /// The messages in all that is kept of a session, on the way to where its
    /// conversation is now: its last entry.
    fn said(&self, kept: &str) -> Vec<Said> {
        let entries = kept.lines().filter_map(|line| self.entry(line));
        let entries: Vec<Value> = entries.collect();
        let leaf = entries.last().map(|entry| entry["id"].clone());
        let kept = json!({ "leafId": leaf, "entries": entries });
        let past = (self.kind.past)(&kept, self.epoch);
        past.into_iter().filter_map(message).collect()
    }

    /// The entry in a line, with no more than there is to look through: of one
    /// that nothing was said in only its place, as the way goes over it.
    fn entry(&self, line: &str) -> Option<Value> {
        // A line that is still being written is none yet.
        let read: Line = serde_json::from_str(line).ok()?;
        if matches!(&*read.kind, "session" | "title") {
            return None;
        }
        let role = read.message.and_then(|message| message.role);
        if !(self.kind.has_words)(&read.kind, role.as_deref(), line) {
            return Some(json!({ "type": "", "id": read.id, "parentId": read.parent }));
        }
        let mut entry: Value = serde_json::from_str(line).ok()?;
        if let Some(blocks) = entry["message"]["content"].as_array_mut() {
            blocks.retain(|block| block["type"] != "toolCall" && block["type"] != "thinking");
        }
        Some(entry)
    }
}

impl Keeper for Files {
    /// Those of subagents are a folder further down.
    fn files(&self) -> HashMap<String, PathBuf> {
        let within = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
        let mut files = HashMap::new();
        let mut take = |file: &Path| {
            let name = file.file_name().and_then(|name| name.to_str());
            let name = name.and_then(|name| name.strip_suffix(ENDING));
            if let Some((_, id)) = name.and_then(|name| name.rsplit_once('_')) {
                files.insert(id.to_owned(), file.to_owned());
            }
            name.is_some()
        };
        for one in within(&self.folder) {
            let one = one.path();
            if !take(&one) {
                for file in within(&one) {
                    take(&file.path());
                }
            }
        }
        files
    }

    fn read(&self, file: &Path) -> io::Result<Vec<Said>> {
        Ok(self.said(&String::from_utf8_lossy(&fs::read(file)?)))
    }
}

/// What tells what a line of a file is.
#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow, rename = "type")]
    kind: Cow<'a, str>,
    #[serde(borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(borrow, rename = "parentId")]
    parent: Option<Cow<'a, str>>,
    #[serde(borrow)]
    message: Option<Role<'a>>,
}

#[derive(Deserialize)]
struct Role<'a> {
    #[serde(borrow)]
    role: Option<Cow<'a, str>>,
}

/// The message in what a past has, if it is one.
fn message(past: Past) -> Option<Said> {
    let (at, users, text) = match past {
        Past::Prompt { at, text } => (at, true, text.to_string()),
        Past::Answered {
            at,
            question,
            answer,
        } => (at, true, find::answered(&question, &answer)),
        Past::Event {
            at,
            event: Event::TextChunk(text),
        } => (at, false, markdown::plain_all(&text)),
        Past::Event { .. } => return None,
    };
    Some(Said { at, users, text })
}
