//! What is set otherwise for the threads' processes than the user has it: in a
//! file of settings that go before the user's own, for those processes only.
//!
//! OMP keeps the computer awake by itself while its agent works, also where
//! the user has the app not do so, and while it waits for them. Where the
//! app does it ([`crate::awake`]) that is left to it. And a title
//! ([`super::titles`]) gets no icon and code for a terminal's tabs, which would
//! take another request.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::json;

use super::voice_engines::write;

/// Where that file is.
static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

/// So it is for the agents that are started from now on. `folder` is the app's
/// own, and `awake` is whether it sees to the computer's sleep.
pub(crate) fn keep_in(folder: &Path, awake: bool) {
    let mut settings = json!({ "title": { "icons": "boring" } });
    if awake {
        settings["power"] = json!({ "sleepPrevention": "off" });
    }
    match write(folder, "agents.yml", &settings.to_string()) {
        // Every app there is in this process has the same one.
        Ok(at) => drop(SETTINGS.set(at.into())),
        Err(error) => log::warn!("618code: {error}"),
    }
}

/// What a thread's process is started with for it. OMP does not start with
/// a file that is gone.
pub(super) fn args() -> Vec<String> {
    let settings = SETTINGS.get().filter(|at| at.exists());
    settings.map_or_else(Vec::new, |at| {
        vec!["--config".to_owned(), at.to_string_lossy().into_owned()]
    })
}
