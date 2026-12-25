//! Where OMP keeps its conversations, and what is said in one: for what looks
//! for words in them ([`crate::search`]), and for who reads one again
//! ([`crate::kept`]).

use std::path::PathBuf;

use serde_json::Value;

use super::{history, home};
use crate::kept::Format;
use crate::search::files::{Files, Kind};

/// Where OMP on this computer keeps them.
pub(super) fn folder() -> PathBuf {
    home::folder("XDG_DATA_HOME").join("sessions")
}

/// The ones in `folder`.
pub(crate) fn within(folder: PathBuf) -> Files {
    let kind = Kind {
        has_words,
        past: |kept| history::past(history::branch(kept), "", 0, || 0).past,
    };
    Files::new(folder, kind)
}

fn has_words(kind: &str, role: Option<&str>, line: &str) -> bool {
    match (kind, role) {
        ("message", Some("user" | "assistant" | "custom")) => true,
        // What the user answered is with what the tool that asked gave back.
        ("message", Some("toolResult")) => line.contains(r#""answers":["#),
        ("custom_message", _) => true,
        _ => false,
    }
}

/// What a process notes as it ends, and why.
const EXIT: &str = "session_exit";

/// How a file of 19.4 to 19.8 is written. OMP goes on with a session under the
/// newest of the files that say to continue it: it begins another one where two
/// processes wrote to the first.
pub(crate) const FORMAT: Format = Format {
    entries: &[
        "branch_summary",
        "compaction",
        "credential_pin",
        "custom",
        "custom_message",
        "label",
        "message",
        "mode_change",
        "model_change",
        "model_preset",
        "model_usage",
        "reset_boundary",
        "sampling_change",
        "service_tier_change",
        "session_init",
        "thinking_level_change",
        "title_change",
        "ttsr_injection",
    ],
    tells: |kind, custom| history::tells(kind, custom) || custom == EXIT,
    is_mended,
    in_its_folder: false,
    goes_on_elsewhere: true,
};

/// Whether a process was ended before what it was at had an answer: the next one
/// writes down what came of the calls that ran, and that the turn was stopped.
fn is_mended(kept: &Value) -> bool {
    let mut at = &kept["leafId"];
    let mut ended = false;
    for entry in kept["entries"].as_array().into_iter().flatten().rev() {
        if entry["id"] != *at {
            continue;
        }
        at = &entry["parentId"];
        let message = &entry["message"];
        match message["role"].as_str() {
            Some("user" | "toolResult") => return ended,
            Some("assistant") => {
                let blocks = message["content"].as_array();
                let calls = |blocks: &Vec<Value>| blocks.iter().any(|of| of["type"] == "toolCall");
                return ended && blocks.is_some_and(calls);
            }
            // One that was looked at since may have ended well.
            _ if entry["customType"] == EXIT => {
                let data = &entry["data"];
                let calls = data["pendingToolCalls"].as_array();
                ended |= data["kind"] != "normal" || calls.is_some_and(|of| !of.is_empty());
            }
            _ => {}
        }
    }
    false
}
