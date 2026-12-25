//! A title for a conversation in a few words, as OMP has a small model write
//! one: by its command `/rename` without a name, which it carries out beside a
//! turn that runs. What a terminal does by itself is turned off over RPC.
//!
//! The model is the one of OMP's role `tiny` or, without one, of `commit` or
//! `smol`, and at last the conversation's own. OMP keeps the title with the
//! session, and what the model took: the ledger finds that there.
//!
//! Another agent's conversation gets one in the same way ([`ask`]): what the
//! user said in it is made a session of the app's own, which OMP is asked for
//! a title of, and is asked nothing else. It says that it goes on with the
//! other, so that what it cost is told of that ([`crate::ledger`]).

use std::fs;
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::context::Asking;
use super::local::Local;
use super::process::{Ends, Frame, Line, Programs};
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
/// Where the sessions are that are only there for a title, in the app's folder.
pub(crate) const FOLDER: &str = "titles";
/// How much of what the user said is given: OMP takes less of it.
const SAID: usize = 1_000;
/// How long OMP is given. It takes a second.
const PATIENCE: Duration = Duration::from_secs(60);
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
    /// it is, where no other command is at work.
    pub(super) fn title_told(&mut self, text: &Value) -> bool {
        let text = text.as_str().unwrap_or_default();
        let others = self.asking == Asking::Asked || self.local.as_ref().is_some_and(Local::is_own);
        let is_it = self.titling && (!others || is_told(text));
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
    /// What the user said in it.
    pub(crate) said: Vec<SharedString>,
    /// When it is, by the system's clock.
    pub(crate) at: i64,
}

/// Has OMP write a title, with a session in `folder`, which is the app's own. It
/// waits for that: a title, or why there is none.
pub(crate) fn ask(
    omp: &dyn Programs,
    folder: &Path,
    wanted: &Wanted,
) -> Result<SharedString, String> {
    let failed = |error: std::io::Error| format!("There is no session for it: {error}");
    fs::create_dir_all(folder).map_err(failed)?;
    let at = folder.join(format!("{}.jsonl", wanted.name));
    fs::write(&at, session(folder, wanted)).map_err(failed)?;
    let (folder, at) = (folder.to_string_lossy(), at.to_string_lossy());
    let mut args = vec![
        "--mode",
        "rpc-ui",
        "--session-dir",
        &folder,
        "--resume",
        &at,
    ];
    args.extend([
        "--no-tools",
        "--no-lsp",
        "--no-extensions",
        "--no-skills",
        "--no-rules",
        "--no-context-files",
    ]);
    let args = args.into_iter().map(str::to_owned);
    let (says, heard) = channel();
    let process = omp.start(
        &folder,
        &args.chain(power::args()).collect::<Vec<_>>(),
        &[],
        // It has what the model took to write down.
        Ends::ByItself,
        Box::new(move |frame| {
            // It says more as it ends, to nobody.
            let _ = says.send(frame);
        }),
    )?;
    process.send(Line::Json(asks()));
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

/// A session as OMP keeps one, in which the user said that and nobody answered.
fn session(folder: &Path, wanted: &Wanted) -> String {
    let time = chrono::DateTime::from_timestamp_millis(wanted.at).unwrap_or_default();
    let time = time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut header = json!({
        "type": "session", "version": 3, "id": wanted.name, "timestamp": time,
        "cwd": folder.to_string_lossy(),
    });
    if let Some(session) = &wanted.session {
        header["continuationOf"] = session.as_str().into();
    }
    let id = |at: usize| format!("{at:08x}");
    let said = wanted.said.iter().enumerate().map(|(at, text)| {
        let text: String = text.chars().take(SAID).collect();
        json!({
            "type": "message", "id": id(at), "parentId": at.checked_sub(1).map(id),
            "timestamp": time, "message": {
                "role": "user", "content": [{ "type": "text", "text": text }],
                "attribution": "user", "timestamp": wanted.at,
            },
        })
    });
    let lines = [header].into_iter().chain(said);
    lines.map(|line| format!("{line}\n")).collect()
}
