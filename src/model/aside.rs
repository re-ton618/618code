//! The threads that are out of the way, and how one comes back.

use super::thread::Known;
use super::{Effect, Model, ThreadId};

impl Model {
    /// An archived thread is in the lists again, as the one used last. No tab
    /// opens.
    pub(super) fn bring_back(&mut self, id: ThreadId) -> Vec<Effect> {
        let archived = self.threads.get_mut(&id).filter(|thread| thread.archived);
        let Some(thread) = archived else {
            return Vec::new();
        };
        thread.archived = false;
        // It was archived while its agent was asked for what was said, and
        // the answer went nowhere.
        if thread.known == Known::Reading {
            thread.known = Known::Unread;
        }
        self.recent.retain(|&other| other != id);
        self.recent.insert(0, id);
        vec![Effect::SaveWork]
    }
}
