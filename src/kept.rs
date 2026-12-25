//! What was said in a conversation, read from the file its agent keeps it in:
//! what that would answer to `get_entries`, long before one that is started for
//! it could, and the title. The agent's own history makes the past of it, as of
//! the answer.
//!
//! It is told only where it is surely that answer. The agent is asked, as it
//! always can be, where there is no file, where anything in it is not known
//! here or still being written, where the conversation went on in another one,
//! and where the agent would add to it first as it goes on with it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::omp::lines::parse;

/// The version both agents write.
const VERSION: u32 = 3;
/// The most that is taken in of the entries a past is told of, in bytes: OMP
/// answers with no more, and the past is made on the UI's thread.
const MOST: usize = 64 << 20;
/// How the line of a message begins, as both write it: that is read at once, and
/// of all others first what they are.
const MESSAGE: &[u8] = br#"{"type":"message","#;
/// The type of the entries that Pi keeps a title in.
const NAMED: &str = "session_info";
/// How much of a file has the header of it for sure.
const HEAD: usize = 4_096;
/// How many files are looked into at once: a slow disk or a network takes its
/// time for each, and there are hundreds.
const AT_ONCE: usize = 16;

/// What is to be known of the files of an agent.
pub(crate) struct Format {
    /// The types its entries have. With another one something may be meant that
    /// is not known here.
    pub(crate) entries: &'static [&'static str],
    /// Whether a past is told of an entry of this type, or this custom one. Of
    /// all others only the place counts, as the way goes over them.
    pub(crate) tells: fn(&str, &str) -> bool,
    /// Whether the agent adds what lacks at the end of `{ entries, leafId }` as
    /// it goes on with that.
    pub(crate) is_mended: fn(&Value) -> bool,
    /// It goes on with a session only in the folder that was begun in.
    pub(crate) in_its_folder: bool,
    /// It may go on with one in another file, which names the one before it.
    pub(crate) goes_on_elsewhere: bool,
}

/// What a file was as all that is in it was told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mark {
    file: PathBuf,
    size: u64,
    changed: Option<SystemTime>,
}

impl Mark {
    fn of(file: &Path) -> io::Result<Self> {
        let is = fs::metadata(file)?;
        Ok(Self {
            file: file.to_owned(),
            size: is.len(),
            changed: is.modified().ok(),
        })
    }

    /// Whether nothing was written to it since.
    pub(crate) fn holds(&self) -> bool {
        self.changed.is_some() && Self::of(&self.file).is_ok_and(|now| now == *self)
    }
}

/// The first line, but for the title OMP has before it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Header {
    #[serde(rename = "type")]
    kind: String,
    version: u32,
    id: String,
    cwd: String,
    title: String,
}

/// What tells what an entry is, and its place.
#[derive(Deserialize)]
struct Place<'a> {
    #[serde(borrow, rename = "type")]
    kind: Cow<'a, str>,
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow, rename = "parentId")]
    parent: Option<Cow<'a, str>>,
    #[serde(borrow, rename = "customType")]
    custom: Option<Cow<'a, str>>,
    /// What the conversation is called from then on, in a [`NAMED`].
    #[serde(borrow)]
    name: Option<Cow<'a, str>>,
    /// Where the conversation is after it, if that is not the entry itself. That
    /// it is nowhere is said too.
    #[serde(default, rename = "activeLeafId", deserialize_with = "is_there")]
    leaf: Option<Value>,
}

fn is_there<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

/// What is kept of the `session` in one of the `files`, which are by session,
/// as `{ entries, leafId, title, mark }`; or why its agent, which works in
/// `folder`, is to be asked for it.
pub(crate) fn read(
    files: &HashMap<String, PathBuf>,
    format: &Format,
    session: &str,
    folder: &str,
) -> Result<Value, String> {
    let file = files.get(session).ok_or("there is no file of it")?;
    thread::scope(|scope| {
        let elsewhere = scope.spawn(|| format.goes_on_elsewhere && went_on(files, file, session));
        let kept = told(file, format, session, folder);
        match elsewhere.join() {
            Ok(false) => kept,
            _ => Err("it went on in another file".to_owned()),
        }
    })
}

fn told(file: &Path, format: &Format, session: &str, folder: &str) -> Result<Value, String> {
    // What is written from now on is new, though it may be read already.
    let mark = Mark::of(file).map_err(says)?;
    let mut lines = Lines(BufReader::new(File::open(file).map_err(says)?), Vec::new());
    let mut header: Header = lines.next_as()?;
    let mut title = std::mem::take(&mut header.title);
    if header.kind == "title" {
        // This is the one that holds, even if it is none.
        header = lines.next_as()?;
    }
    if (&*header.kind, header.version, &*header.id) != ("session", VERSION, session) {
        return Err(format!("its header is of version {}", header.version));
    }
    if format.in_its_folder && !is_same(&header.cwd, folder) {
        return Err("it is of another folder".to_owned());
    }
    let (mut entries, mut leaf, mut taken) = (Vec::new(), Value::Null, 0);
    while let Some(line) = lines.next()? {
        let mut entry = entry(line, format)?;
        if entry.is_whole {
            taken += line.len();
        }
        if taken > MOST {
            return Err("it is too long".to_owned());
        }
        title = entry.title.take().unwrap_or(title);
        leaf = entry.leaf.take().unwrap_or_else(|| entry.of["id"].clone());
        entries.push(entry.of);
    }
    if !leaf.is_null() && !entries.iter().rev().any(|of| of["id"] == leaf) {
        return Err("it is at an entry that is not there".to_owned());
    }
    let mut kept = json!({ "leafId": leaf, "title": title, "mark": mark });
    kept["entries"] = entries.into();
    if (format.is_mended)(&kept) {
        return Err("it was cut off".to_owned());
    }
    Ok(kept)
}

/// What the file of the `session` is now; none where the conversation is not in
/// it any more.
pub(crate) fn mark(
    files: &HashMap<String, PathBuf>,
    format: &Format,
    session: &str,
) -> Option<Mark> {
    let file = files.get(session)?;
    let mark = Mark::of(file).ok()?;
    let elsewhere = format.goes_on_elsewhere && went_on(files, file, session);
    (!elsewhere).then_some(mark)
}

struct Entry {
    of: Value,
    /// It has all that a past is told of, and not only its place.
    is_whole: bool,
    leaf: Option<Value>,
    title: Option<String>,
}

fn entry(line: &[u8], format: &Format) -> Result<Entry, String> {
    if line.starts_with(MESSAGE) {
        let of = parse(line).map_err(says)?;
        if of["id"].is_string() {
            let leaf = of.get("activeLeafId").cloned();
            return Ok(Entry {
                of,
                is_whole: true,
                leaf,
                title: None,
            });
        }
    }
    let place: Place = serde_json::from_slice(line).map_err(says)?;
    if !format.entries.contains(&&*place.kind) {
        return Err(format!("it has a {}", place.kind));
    }
    let custom = place.custom.as_deref().unwrap_or_default();
    let is_whole = (format.tells)(&place.kind, custom);
    let of = match is_whole {
        true => parse(line).map_err(says)?,
        false => json!({ "type": place.kind, "id": place.id, "parentId": place.parent }),
    };
    Ok(Entry {
        of,
        is_whole,
        leaf: place.leaf,
        title: place
            .name
            .filter(|_| place.kind == NAMED)
            .map(Cow::into_owned),
    })
}

fn says(why: impl ToString) -> String {
    why.to_string()
}

struct Lines(BufReader<File>, Vec<u8>);

impl Lines {
    /// The next one; none at the end. One without its end is an entry all the
    /// same if it is whole, and else no JSON.
    fn next(&mut self) -> Result<Option<&[u8]>, String> {
        self.1.clear();
        let read = self.0.read_until(b'\n', &mut self.1).map_err(says)?;
        Ok((read > 0).then_some(&self.1))
    }

    fn next_as<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, String> {
        let line = self.next()?.ok_or("it is empty")?;
        serde_json::from_slice(line).map_err(says)
    }
}

/// Whether a file beside this one goes on with its session. It began later, and
/// says so in its header.
fn went_on(files: &HashMap<String, PathBuf>, file: &Path, session: &str) -> bool {
    let names = format!(r#""continuationOf":"{session}""#);
    let names_it = |other: &PathBuf| {
        let mut head = [0; HEAD];
        let read = File::open(other).and_then(|mut other| other.read(&mut head));
        let head = &head[..read.unwrap_or_default()];
        head.windows(names.len()).any(|of| of == names.as_bytes())
    };
    let later = files
        .values()
        .filter(|other| other.parent() == file.parent() && other.file_name() > file.file_name());
    let later: Vec<&PathBuf> = later.collect();
    let share = later.len().div_ceil(AT_ONCE).max(1);
    thread::scope(|scope| {
        let looks = later.chunks(share).map(|share| {
            let mut share = share.iter();
            scope.spawn(move || share.any(|other| names_it(other)))
        });
        let looks: Vec<_> = looks.collect();
        looks.into_iter().any(|look| look.join().unwrap_or(true))
    })
}

fn is_same(one: &str, other: &str) -> bool {
    let real = |of| fs::canonicalize(of).ok();
    one == other || real(one).is_some_and(|one| Some(one) == real(other))
}

/// The file an agent has of the `session` that it answers so of.
#[cfg(test)]
pub(crate) fn file_of(answer: &Value, session: &str, folder: &str) -> String {
    let header = json!({ "type": "session", "version": VERSION, "id": session, "cwd": folder,
        "title": "Look at colors" });
    let entries = answer["entries"].as_array().unwrap();
    let lines = [&header].into_iter().chain(entries);
    lines.map(|line| format!("{line}\n")).collect()
}
