//! The files OMP keeps its conversations in, for what looks for words in them
//! ([`crate::search`]). They are only read.
//!
//! What of one is a message of the user's or the agent's is what the
//! conversation shows ([`super::history`]). Most of a file is what tools
//! printed, which is no message: those lines are not taken apart.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{history, home};
use crate::agent::{Event, Millis, Past};
use crate::markdown;
use crate::model::find;
use crate::search::{Keeper, Said};

const ENDING: &str = ".jsonl";

/// Where OMP on this computer keeps them.
pub(super) fn folder() -> PathBuf {
    home::folder("XDG_DATA_HOME").join("sessions")
}

pub(crate) struct Sessions {
    /// Has a folder for each that OMP was run in, with the files in it.
    folder: PathBuf,
    /// When the app started, in milliseconds of the system's clock.
    epoch: Millis,
}

impl Sessions {
    pub(crate) fn new(folder: PathBuf, epoch: Millis) -> Self {
        Self { folder, epoch }
    }
}

impl Keeper for Sessions {
    /// A file is called by when its session began and by its id. Those of
    /// subagents are a folder further down.
    fn files(&self) -> HashMap<String, PathBuf> {
        let within = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
        let mut files = HashMap::new();
        for file in within(&self.folder).flat_map(|folder| within(&folder.path())) {
            let name = file.file_name();
            let name = name.to_str().and_then(|name| name.strip_suffix(ENDING));
            if let Some((_, id)) = name.and_then(|name| name.rsplit_once('_')) {
                files.insert(id.to_owned(), file.path());
            }
        }
        files
    }

    fn read(&self, file: &Path) -> io::Result<Vec<Said>> {
        let kept = String::from_utf8_lossy(&fs::read(file)?).into_owned();
        Ok(said(&kept, self.epoch))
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

/// The messages in all that is kept of a session, on the way to where its
/// conversation is now: its last entry.
fn said(kept: &str, epoch: Millis) -> Vec<Said> {
    let entries: Vec<Value> = kept.lines().filter_map(entry).collect();
    let leaf = entries.last().map(|entry| entry["id"].clone());
    let kept = json!({ "leafId": leaf, "entries": entries });
    let messages = history::branch(&kept);
    let past = history::past(messages, "", epoch, || 0).past;
    past.into_iter().filter_map(message).collect()
}

/// The entry in a line, with no more than there is to look through: of one
/// that nothing was said in only its place, as the way goes over it.
fn entry(line: &str) -> Option<Value> {
    // A line that is still being written is none yet.
    let read: Line = serde_json::from_str(line).ok()?;
    if matches!(&*read.kind, "session" | "title") {
        return None;
    }
    let role = read.message.and_then(|message| message.role);
    let has_words = match (&*read.kind, role.as_deref()) {
        ("message", Some("user" | "assistant" | "custom")) => true,
        // What the user answered is with what the tool that asked gave back.
        ("message", Some("toolResult")) => line.contains(r#""answers":["#),
        ("custom_message", _) => true,
        _ => false,
    };
    if !has_words {
        return Some(json!({ "type": "", "id": read.id, "parentId": read.parent }));
    }
    let mut entry: Value = serde_json::from_str(line).ok()?;
    if let Some(blocks) = entry["message"]["content"].as_array_mut() {
        blocks.retain(|block| block["type"] != "toolCall" && block["type"] != "thinking");
    }
    Some(entry)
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
