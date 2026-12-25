//! OMP keeps the computer awake by itself while its agent works, also where
//! the user has the app not do so, and while it waits for them. Where the
//! app does it ([`crate::awake`]) the agents it starts are told to leave
//! that alone: in a file of settings that go before the user's own, for
//! those processes only.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::json;

use super::voice_engines::write;

/// Where that file is.
static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

/// The agents that are started from now on leave the computer's sleep to the
/// app, whose own folder this is.
pub(crate) fn leave_to_app(folder: &Path) {
    let settings = json!({ "power": { "sleepPrevention": "off" } });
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
