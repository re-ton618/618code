//! Where OMP keeps its conversations, and what is said in one, for what looks
//! for words in them ([`crate::search`]).

use std::path::PathBuf;

use super::{history, home};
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
