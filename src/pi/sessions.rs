//! Where Pi keeps its conversations, by its own rule, and what is said in one:
//! for what looks for words in them ([`crate::search`]), and for who reads one
//! again ([`crate::kept`]).

use std::env;
use std::fs;
use std::path::{Path, PathBuf, is_separator};

use serde_json::Value;

use super::history;
use crate::kept::Format;
use crate::search::files::{Files, Kind};

/// The folder of the user's Pi on this computer.
pub(super) fn home() -> PathBuf {
    home_in(&env::home_dir().unwrap_or_default(), variable)
}

/// Where Pi on this computer keeps them.
pub(super) fn folder() -> PathBuf {
    folder_in(&env::home_dir().unwrap_or_default(), variable)
}

fn variable(name: &str) -> Option<String> {
    env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}

/// The place that a variable or a setting of Pi's names.
fn at(home: &Path, place: String) -> PathBuf {
    match place.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(is_separator) => {
            home.join(rest.trim_start_matches(is_separator))
        }
        _ => PathBuf::from(place),
    }
}

fn set_to(home: &Path, name: &str, set: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = set(name).filter(|value| !value.is_empty());
    set.map(|place| at(home, place))
}

/// Pi's folder in the `home` of a user, with the variables that are `set`.
fn home_in(home: &Path, set: impl Fn(&str) -> Option<String>) -> PathBuf {
    set_to(home, "PI_CODING_AGENT_DIR", set).unwrap_or_else(|| home.join(".pi/agent"))
}

/// The same, in the `home` of a user, with the variables that are `set`: where
/// one of them or Pi's settings say, or else in Pi's folder. A place that is
/// told from the folder Pi runs in is another for each of those: such a one is
/// passed over.
pub(super) fn folder_in(home: &Path, set: impl Fn(&str) -> Option<String>) -> PathBuf {
    let agent = home_in(home, &set);
    let in_settings = || {
        let settings = fs::read(agent.join("settings.json")).ok()?;
        let settings: Value = serde_json::from_slice(&settings).ok()?;
        let place = settings["sessionDir"].as_str()?;
        (!place.is_empty()).then(|| at(home, place.to_owned()))
    };
    set_to(home, "PI_CODING_AGENT_SESSION_DIR", &set)
        .or_else(in_settings)
        .filter(|place| place.is_absolute())
        .unwrap_or_else(|| agent.join("sessions"))
}

/// The ones in `folder`.
pub(crate) fn within(folder: PathBuf) -> Files {
    let kind = Kind {
        has_words: |kind, role, _| kind == "message" && matches!(role, Some("user" | "assistant")),
        past: |kept| history::past(kept, "", 0, || 0),
    };
    Files::new(folder, kind)
}

/// How a file is written, by Pi's `session-format.md` of 1.11.
pub(crate) const FORMAT: Format = Format {
    entries: &[
        "branch_summary",
        "compaction",
        "context_edit",
        "custom",
        "custom_message",
        "label",
        "message",
        "model_change",
        "session_info",
        "thinking_level_change",
        "usage",
    ],
    tells: |kind, _| {
        [
            "compaction",
            "context_edit",
            "custom_message",
            "message",
            "usage",
        ]
        .contains(&kind)
    },
    is_mended: |_| false,
    in_its_folder: true,
    goes_on_elsewhere: false,
};
