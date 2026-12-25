//! What is set otherwise for the threads' processes than the user has it: in a
//! file of settings that go before the user's own, for those processes only.
//!
//! OMP keeps the computer awake by itself while its agent works, also where
//! the user has the app not do so, and while it waits for them. Where the
//! app does it ([`crate::awake`]) that is left to it. And a title
//! ([`super::titles`]) gets no icon and code for a terminal's tabs, which would
//! take another request.

use std::sync::OnceLock;

use serde_json::json;

use super::own;

/// Whether the app sees to the computer's sleep.
static AWAKE: OnceLock<bool> = OnceLock::new();

/// So it is for the agents that are started from now on.
pub(crate) fn see_to(awake: bool) {
    // Every app there is in this process says the same.
    let _ = AWAKE.set(awake);
}

/// What a thread's process is started with for it.
pub(super) fn args() -> Vec<String> {
    let Some(awake) = AWAKE.get() else {
        return Vec::new();
    };
    let mut settings = json!({ "title": { "icons": "boring" } });
    if *awake {
        settings["power"] = json!({ "sleepPrevention": "off" });
    }
    match own::settings("agents.yml", &settings.to_string()) {
        Ok(at) => vec!["--config".to_owned(), at],
        // It can do without.
        Err(error) => {
            log::warn!("618code: {error}");
            Vec::new()
        }
    }
}
