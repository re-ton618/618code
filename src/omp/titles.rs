//! A title for a conversation in a few words, as OMP has a small model write
//! one: by its command `/rename` without a name, which it carries out beside a
//! turn that runs. What a terminal does by itself is turned off over RPC.
//!
//! The model is the first of OMP's roles `tiny`, `commit` and `smol` that is
//! set, and else, or where that fails, the conversation's own. OMP keeps the
//! title with the session, and what the model took: the ledger finds that there.
//!
//! Another agent's conversation gets one in the same way ([`ask`]): what the
//! user said in it is made a session of the app's own, which OMP is asked for
//! a title of, and is asked nothing else. The last model it tries is its own
//! default then. That session goes at once. Only what it cost stays, as one that
//! goes on with the other conversation, so that it is told of that, and goes too
//! once the ledger has it ([`crate::ledger`]).
//!
//! OMP notes in the user's `~/.omp` every session that is not in its own folder,
//! and nothing turns that off. So they all have one path and one id, one after
//! the other: that is one note, however many titles there are.

use std::fs;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::context::Asking;
use super::local::Local;
use super::process::{Ends, Frame, Line, Programs};
use super::voice_engines::write;
use super::{Link, power};
use crate::agent::Event;

/// The id of the command.
pub(super) const TITLE: &str = "title";
const COMMAND: &str = "/rename";
/// What OMP says as it is done with it: that it did, or why not.
const TOLD: [&str; 3] = [
    "Session renamed to ",
    "Could not generate a session title",
    "Rename failed: ",
];
/// Where it is noted what titles cost, in the app's folder, and where the one
/// session is meanwhile that is only there for a title.
pub(crate) const COSTS: &str = "titles";
const ASKS_IN: &str = "title";
const SESSION: &str = "session.jsonl";
/// How much of what the user said is given: OMP takes less of it.
const SAID: usize = 1_000;
/// How long OMP is given. It takes a second.
const PATIENCE: Duration = Duration::from_secs(60);
/// And how long to leave, once it said that.
const LEAVES: Duration = Duration::from_secs(5);
/// The longest code before a title, and icon before that, in letters.
const LONGEST_MARK: usize = 8;

impl Link {
    pub(super) fn ask_title(&mut self) {
        if self.hears() {
            self.titling = true;
            self.send(asks());
        }
    }

    /// Takes in what a command says where it is of the title, whether there is
    /// one or not: neither is the user's to read. In other words than are known
    /// it is, where one was asked for and no other command is at work.
    pub(super) fn title_told(&mut self, text: &Value) -> bool {
        let text = text.as_str().unwrap_or_default();
        let others = self.asking == Asking::Asked || self.local.as_ref().is_some_and(Local::is_own);
        let is_it = is_told(text) || (self.titling && !others);
        self.titling &= !is_it;
        is_it
    }
}

fn asks() -> Value {
    json!({ "id": TITLE, "type": "prompt", "message": COMMAND })
}

fn is_told(text: &str) -> bool {
    TOLD.iter().any(|how| text.starts_with(how))
}

/// Tells of the title the session has, if it has one.
pub(super) fn told(title: &Value, tell: &mut impl FnMut(Event)) {
    if let Some(title) = read(title) {
        tell(Event::Titled(title));
    }
}

fn read(title: &Value) -> Option<SharedString> {
    let title = plain(title.as_str()?);
    (!title.trim().is_empty()).then(|| title.to_owned().into())
}

/// The title without what OMP puts before one for a terminal's tabs, an icon
/// and a code: "\u{1f511} LOGIN: Fix the login".
fn plain(title: &str) -> &str {
    let unmarked = || {
        let (icon, rest) = title.split_once(' ')?;
        let (code, words) = rest.split_once(": ")?;
        let is_icon = !icon.is_empty()
            && icon.chars().count() <= LONGEST_MARK
            && icon.chars().all(|of| !of.is_ascii());
        let is_code = (1..=LONGEST_MARK).contains(&code.len())
            && code
                .bytes()
                .all(|of| of.is_ascii_uppercase() || of.is_ascii_digit());
        (is_icon && is_code).then_some(words)
    };
    unmarked().unwrap_or(title)
}

/// A conversation of another agent's that is to have a title.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    /// What names it here alone.
    pub(crate) name: String,
    /// What its agent knows it by, once it has one.
    pub(crate) session: Option<SharedString>,
    pub(crate) folder: SharedString,
    /// What the user said in it.
    pub(crate) said: Vec<SharedString>,
    /// When it is, by the system's clock.
    pub(crate) at: i64,
}

/// Has OMP write a title, with what it needs for that in `data`, the app's own
/// folder. It waits for it: a title, or why there is none.
pub(crate) fn ask(
    omp: &dyn Programs,
    data: &Path,
    wanted: &Wanted,
) -> Result<SharedString, String> {
    // They share one place.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = data.join(ASKS_IN);
    let title = write(&folder, SESSION, &session(&folder, wanted))
        .and_then(|at| ask_of(omp, &folder.to_string_lossy(), &at));
    // It may have cost something without one too.
    let kept = fs::read_to_string(folder.join(SESSION)).unwrap_or_default();
    if let Some(cost) = cost(&kept, wanted)
        && let Err(why) = write(&data.join(COSTS), &format!("{}.jsonl", wanted.name), &cost)
    {
        log::warn!("618code: what a title cost is not noted: {why}");
    }
    tidy(data);
    title
}

/// Takes away what is only there while a title is written, which the end of the
/// app may have cut off.
pub(crate) fn tidy(data: &Path) {
    let _ = fs::remove_dir_all(data.join(ASKS_IN));
}

/// Asks for a title of the session `at` this place, and sees OMP out.
fn ask_of(omp: &dyn Programs, folder: &str, at: &str) -> Result<SharedString, String> {
    let args = [
        "--mode",
        "rpc-ui",
        "--session-dir",
        folder,
        "--resume",
        at,
        "--no-tools",
        "--no-lsp",
        "--no-extensions",
        "--no-skills",
        "--no-rules",
        "--no-context-files",
    ];
    let args = args.map(str::to_owned).into_iter().chain(power::args());
    let (says, heard) = channel();
    let process = omp.start(
        folder,
        &args.collect::<Vec<_>>(),
        &[],
        Ends::Soon,
        Box::new(move |frame| {
            let _ = says.send(frame);
        }),
    )?;
    process.send(Line::Json(asks()));
    let title = answer(&heard);
    drop(process);
    // It still writes in the folder.
    let until = Instant::now() + LEAVES;
    while let Ok(Frame::Said(_)) =
        heard.recv_timeout(until.saturating_duration_since(Instant::now()))
    {}
    title
}

fn answer(heard: &Receiver<Frame>) -> Result<SharedString, String> {
    let until = Instant::now() + PATIENCE;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match heard.recv_timeout(left) {
            Ok(Frame::Said(said)) => {
                let why = match said["type"].as_str() {
                    Some("session_info_update") => match read(&said["title"]) {
                        Some(title) => return Ok(title),
                        None => continue,
                    },
                    Some("command_output") => &said["text"],
                    Some("response") if said["success"] == false => &said["error"],
                    _ => continue,
                };
                return Err(why.as_str().unwrap_or_default().to_owned());
            }
            Ok(Frame::Gone(why)) => return Err(why),
            Err(_) => return Err("OMP did not answer.".to_owned()),
        }
    }
}

/// The first line of a session.
fn header(id: &str, folder: &str, at: i64) -> Value {
    json!({
        "type": "session", "version": 3, "id": id, "timestamp": time(at), "cwd": folder,
    })
}

fn time(at: i64) -> String {
    let time = chrono::DateTime::from_timestamp_millis(at).unwrap_or_default();
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn lines(of: impl IntoIterator<Item = Value>) -> String {
    of.into_iter().map(|line| format!("{line}\n")).collect()
}

/// A session as OMP keeps one, in which the user said that and nobody answered.
fn session(folder: &Path, wanted: &Wanted) -> String {
    let id = |at: usize| format!("{at:08x}");
    let said = wanted.said.iter().enumerate().map(|(at, text)| {
        let text: String = text.chars().take(SAID).collect();
        json!({
            "type": "message", "id": id(at), "parentId": at.checked_sub(1).map(id),
            "timestamp": time(wanted.at), "message": {
                "role": "user", "content": [{ "type": "text", "text": text }],
                "attribution": "user", "timestamp": wanted.at,
            },
        })
    });
    let header = header("618code-title", &folder.to_string_lossy(), wanted.at);
    lines([header].into_iter().chain(said))
}

/// What the ledger is to know of the session that OMP `kept`, without a word of
/// what was said; none where no model was asked.
fn cost(kept: &str, wanted: &Wanted) -> Option<String> {
    let entries = kept
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok());
    let entries = entries.filter_map(|mut entry: Value| {
        entry.as_object_mut()?.remove("completion");
        let is_of_use = matches!(entry["type"].as_str(), Some("model_usage" | "title_change"));
        is_of_use.then_some(entry)
    });
    let entries: Vec<Value> = entries.collect();
    if !entries.iter().any(|entry| entry["type"] == "model_usage") {
        return None;
    }
    let mut header = header(&wanted.name, &wanted.folder, wanted.at);
    if let Some(session) = &wanted.session {
        header["continuationOf"] = session.as_str().into();
    }
    Some(lines([header].into_iter().chain(entries)))
}
