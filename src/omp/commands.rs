//! What OMP knows after a slash in a folder, and which of that is left out.
//!
//! That was found out over RPC, as this app talks to it (19.8.12), or read
//! from how OMP carries them out, for those that change accounts, settings
//! or folders. What is not named here is offered, so that what OMP learns,
//! and all that a user, a project or a plugin adds, shows by itself. What is
//! only hidden still goes to OMP if it is typed.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use nsh_core::prelude::SharedString;
use serde_json::Value;

use super::guard::{self, Way};
use super::process::{Ends, Frame, Programs};
use crate::agent::{Permission, Refused, Slash, Slashes, Trust, Untold, command_in};

/// What a process says of them, as it starts and when they change.
pub(super) const TOLD: &str = "available_commands_update";
/// How long a process that is only to tell of them is given.
const PATIENCE: Duration = Duration::from_secs(20);

/// What changes something the app keeps itself and would not hear of: it is
/// not sent, and the user is told what to do instead.
pub(super) const REFUSED: Refused = &[
    (
        &["move", "cd", "wt", "worktree", "add-dir", "remove-dir"],
        "A thread keeps its folder: choose another on a new thread's page.",
    ),
    (
        &["modelpreset", "prewalk"],
        "The model is set at the left of the message box.",
    ),
    (&["session"], "The app keeps the thread's session itself."),
    (
        &["rename"],
        "The app names its threads: Settings, Layout, has how.",
    ),
];

const HIDDEN: [&str; 26] = [
    // The app has its own.
    "model",
    "switch",
    "effort",
    "usage",
    "retry",
    // Of what the app does itself: the folders and the list of sessions.
    "dirs",
    "pin",
    "unpin",
    // Ends its turn as if the user had stopped it, and shows nothing.
    "fresh",
    // Repeats a message that shows nowhere, until a state that shows
    // nowhere says stop.
    "loop",
    // Last as long as the process, which goes as the thread rests.
    "advisor",
    "computer",
    "skillful",
    // Change OMP's settings for every folder, from within one thread.
    "browser",
    "extended-context",
    "text-tools",
    "forget-approvals",
    // Want a browser or a terminal: they do nothing here.
    "annotate",
    "stats",
    "trace",
    // Print pages for those who work on OMP.
    "changelog",
    "dump",
    "perf",
    // Refuses unless OMP's settings turn it on.
    "security",
    // Accounts and hosts, which are set up in a terminal.
    "marketplace",
    "ssh",
];

/// What OMP would take for a command, but the app does under these names: what
/// it lets through is a message that begins like one.
const TAKEN: [&str; 4] = ["model", "models", "switch", "effort"];

/// `text` as OMP is to get it: past a space it is no command to it.
pub(super) fn worded(text: &str) -> String {
    let (name, _) = command_in(text);
    let space = if TAKEN.contains(&name) { " " } else { "" };
    format!("{space}{text}")
}

/// What the list `commands` of OMP offers here.
pub(super) fn read(commands: &Value) -> Slashes {
    let mut slashes = Slashes::default();
    let refused = |name: &str| REFUSED.iter().any(|(names, _)| names.contains(&name));
    for command in commands.as_array().into_iter().flatten() {
        let Some(name) = command["name"].as_str() else {
            continue;
        };
        if HIDDEN.contains(&name) || refused(name) {
            continue;
        }
        let about = command["description"].as_str().unwrap_or_default();
        slashes.offered.push(Slash {
            name: name.to_owned().into(),
            about: one_line(about),
            takes: takes(command["input"]["hint"].as_str().unwrap_or_default()),
            skill: command["source"] == "skill",
        });
    }
    slashes
}

fn one_line(text: &str) -> SharedString {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").into()
}

/// The hint, in words where OMP has none of its own for the command.
fn takes(hint: &str) -> SharedString {
    match hint {
        "arguments" => "what to do".into(),
        hint => hint.to_owned().into(),
    }
}

/// Asks a process of its own for them, which has no session and is gone
/// after that. It waits for the answer. `trust` is what the user said of the
/// code in the folder.
pub(crate) fn ask(
    omp: &dyn Programs,
    folder: &str,
    trust: Option<&Trust>,
) -> Result<Slashes, Untold> {
    let way = match omp.loads_code() {
        true => guard::way(omp, folder, trust, Permission::Ask),
        false => Ok(Way::plain(folder)),
    };
    match way.map_err(Untold::Failed)? {
        Way::Goes { within, args } => told(omp, &within, args).map_err(Untold::Failed),
        Way::Asks {
            files,
            mark,
            has_commands,
        } => Err(Untold::Brings(guard::question(files, mark, has_commands))),
    }
}

fn told(omp: &dyn Programs, within: &str, more: Vec<String>) -> Result<Slashes, String> {
    let (says, heard) = channel();
    let args = ["--mode", "rpc-ui", "--no-session"].map(str::to_owned);
    let args: Vec<_> = args.into_iter().chain(more).collect();
    let _process = omp.start(
        within,
        &args,
        &[],
        Ends::ByItself,
        Box::new(move |frame| {
            // It says more as it ends, to nobody.
            let _ = says.send(frame);
        }),
    )?;
    let until = Instant::now() + PATIENCE;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match heard.recv_timeout(left) {
            Ok(Frame::Said(said)) if said["type"] == TOLD => return Ok(read(&said["commands"])),
            Ok(Frame::Said(_)) => {}
            Ok(Frame::Gone(why)) => return Err(why),
            Err(_) => return Err("OMP did not tell its commands.".to_owned()),
        }
    }
}
