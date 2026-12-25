//! Where Pi keeps its conversations, by its own rule, and what is said in one:
//! for what looks for words in them ([`crate::search`]), and for who reads one
//! again ([`crate::kept`]).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::history;
use crate::kept::Format;
use crate::search::files::{Files, Kind};

/// Where Pi on this computer keeps them.
pub(super) fn folder() -> PathBuf {
    folder_in(&env::home_dir().unwrap_or_default(), |name| {
        env::var_os(name).map(|value| value.to_string_lossy().into_owned())
    })
}

/// The same, in the `home` of a user, with the variables that are `set`: where
/// one of them or Pi's settings say, or else in Pi's folder. A place that is
/// told from the folder Pi runs in is another for each of those: such a one is
/// passed over.
pub(super) fn folder_in(home: &Path, set: impl Fn(&str) -> Option<String>) -> PathBuf {
    let at = |place: String| match place.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(place),
    };
    let set_to = |name: &str| set(name).filter(|value| !value.is_empty()).map(at);
    let agent = set_to("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi/agent"));
    let in_settings = || {
        let settings = fs::read(agent.join("settings.json")).ok()?;
        let settings: Value = serde_json::from_slice(&settings).ok()?;
        let place = settings["sessionDir"].as_str()?;
        (!place.is_empty()).then(|| at(place.to_owned()))
    };
    set_to("PI_CODING_AGENT_SESSION_DIR")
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
