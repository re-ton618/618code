//! What Pi knows after a slash in a folder, and which of that is left out.
//!
//! It tells of what extensions, templates and skills add. What its terminal
//! has besides is not there over RPC, where it would go to the model as a
//! message: [`REFUSED`]. Only `/compact` is, as a command of the protocol.

use std::collections::HashSet;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::COMMANDS;
use crate::agent::{Refused, Slash, Slashes, command_in};
use crate::omp::process::{Ends, Frame, Line, Programs};

const COMPACT: &str = "compact";
/// How long a process that is only to tell something is given.
const PATIENCE: Duration = Duration::from_secs(20);

/// What only Pi's terminal has: it is not sent, and the user is told what to
/// do instead.
pub(super) const REFUSED: Refused = &[
    (
        &["resume", "session", "tree", "fork", "clone", "import"],
        "The app keeps the thread's session itself.",
    ),
    (&["name"], "A thread is called after its first message."),
    (
        &["thinking", "scoped-models"],
        "The model and its effort are set at the left of the message box.",
    ),
    (&["copy"], "Copy is under each answer."),
    (
        &[
            "settings",
            "login",
            "logout",
            "trust",
            "llama",
            "reload",
            "hotkeys",
            "changelog",
            "export",
            "share",
            "bug",
            "quit",
        ],
        "Run pi in a terminal for that.",
    ),
];

/// What the list `commands` of Pi offers here, and what the protocol has.
pub(super) fn read(commands: &Value) -> Slashes {
    let mut offered = vec![Slash {
        name: COMPACT.into(),
        about: "Sum the conversation up to make room".into(),
        takes: "what to keep".into(),
        skill: false,
    }];
    let refused = |name: &str| REFUSED.iter().any(|(names, _)| names.contains(&name));
    for command in commands.as_array().into_iter().flatten() {
        let Some(name) = command["name"].as_str().filter(|name| !refused(name)) else {
            continue;
        };
        let about = command["description"].as_str().unwrap_or_default();
        let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
        offered.push(Slash {
            name: name.to_owned().into(),
            about: about.into(),
            // Pi does not tell whether one of an extension takes anything.
            takes: if command["source"] == "extension" {
                SharedString::default()
            } else {
                "what to do".into()
            },
            skill: command["source"] == "skill",
        });
    }
    Slashes { offered }
}

/// Those in the list that extensions carry out.
pub(super) fn of_extensions(commands: &Value) -> HashSet<String> {
    let all = commands.as_array().into_iter().flatten();
    let theirs = all.filter(|command| command["source"] == "extension");
    let names = theirs.filter_map(|command| command["name"].as_str());
    names.map(str::to_owned).collect()
}

/// The command of the protocol that the message `text` is, where it is one.
pub(super) fn compact(id: &str, text: &str) -> Option<Value> {
    let (name, keep) = command_in(text);
    let mut command = json!({ "id": id, "type": "compact" });
    if !keep.trim().is_empty() {
        command["customInstructions"] = keep.trim().into();
    }
    (name == COMPACT).then_some(command)
}

/// Asks a process of its own for what it knows in `folder`. It waits for the
/// answer.
pub(crate) fn ask(pi: &dyn Programs, folder: &str) -> Result<Slashes, String> {
    let ask = json!({ "id": COMMANDS, "type": "get_commands" });
    Ok(read(&answers(pi, folder, [ask])?[0]["commands"]))
}

/// What a process without a session answers to `commands`, in their order. It
/// is gone after that.
pub(super) fn answers<const N: usize>(
    pi: &dyn Programs,
    folder: &str,
    commands: [Value; N],
) -> Result<[Value; N], String> {
    let (says, heard) = channel();
    let args = ["--mode", "rpc", "--no-session"].map(str::to_owned);
    let process = pi.start(
        folder,
        &args,
        &[],
        Ends::ByItself,
        Box::new(move |frame| {
            // It says more as it ends, to nobody.
            let _ = says.send(frame);
        }),
    )?;
    for command in &commands {
        process.send(Line::Json(command.clone()));
    }
    let until = Instant::now() + PATIENCE;
    let mut told = commands.each_ref().map(|_| None);
    while told.iter().any(Option::is_none) {
        let left = until.saturating_duration_since(Instant::now());
        match heard.recv_timeout(left) {
            Ok(Frame::Said(mut said)) => {
                let of = commands.iter().position(|of| of["id"] == said["id"]);
                if let Some(at) = of.filter(|_| said["type"] == "response") {
                    told[at] = Some(said["data"].take());
                } else if said["type"] == "extension_ui_request" {
                    // It may wait for an answer before it tells anything.
                    process.send(Line::Json(json!({
                        "type": "extension_ui_response", "id": said["id"], "cancelled": true,
                    })));
                }
            }
            Ok(Frame::Gone(why)) => return Err(why),
            Err(_) => return Err("Pi did not answer.".to_owned()),
        }
    }
    Ok(told.map(Option::unwrap_or_default))
}
