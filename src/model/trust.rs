//! Whether the code a folder brings may run there: what OMP would run by itself
//! as it starts ([`crate::agent::Brought`]). The user is asked once for a folder
//! that has such, before anything starts in it, and again as what is there
//! changes. Until then all of it waits: a turn as for any approval, and what is
//! only looked at under a strip over the message box.

use super::thread::Known;
use super::threads::order;
use super::{Effect, Millis, Model, ProjectId, Thread, ThreadId, aside, side_questions};
use crate::agent::{Brought, Command, Decision, Tool, Trust};

/// A message that came to a thread that waits for the answer has it need the
/// user, for as long as that waits.
pub(super) fn mind(model: &mut Model, now: Millis) -> Option<Vec<Effect>> {
    let asking = model.threads.values_mut();
    let asking = asking.filter(|thread| thread.of_folder.is_some());
    let changed = asking.filter_map(|thread| thread.is_kept_or_not(now).then_some(()));
    (changed.count() > 0).then(Vec::new)
}

impl Model {
    /// What the thread needs an agent for waits for the user to say whether
    /// what its folder brings may run.
    pub(super) fn asks_of_folder(
        &mut self,
        at: Millis,
        about: ThreadId,
        brought: Brought,
    ) -> Vec<Effect> {
        let asked = brought.asked();
        // It may be for a question about it, which has a tab of its own.
        let side = side_questions::of(self, about);
        let waits = |of: &Thread| of.status.in_turn() || of.known == Known::Reading;
        let side = side.filter(|id| self.threads.get(id).is_some_and(waits));
        let mut effects = Vec::new();
        for id in [Some(about), side].into_iter().flatten() {
            let Some(thread) = self.threads.get_mut(&id) else {
                continue;
            };
            if thread.asked_of_folder() == Some(&asked) {
                continue;
            }
            thread.asks_of_folder(at, &asked);
            if thread.status.in_turn() {
                effects.extend(thread.hears(aside::News::Needs));
            }
        }
        effects
    }

    /// The user answered what `thread` asks of its folder: that is so for all
    /// that work there.
    pub(super) fn trust(&mut self, thread: ThreadId, runs: bool) -> Vec<Effect> {
        let Some(of) = self.threads.get(&thread) else {
            return Vec::new();
        };
        let Some(Tool::Brought(brought)) = of.asked_of_folder().map(|asked| &asked.tool) else {
            return Vec::new();
        };
        let mark = brought.mark.to_string();
        let trust = Trust { runs, mark };
        let id = of.desk.project;
        if let Some(project) = self.projects.iter_mut().find(|of| of.id == id) {
            project.trust = Some(trust.clone());
        }
        self.commands.forget_in(id);
        let decision = match runs {
            true => Decision::AllowOnce,
            false => Decision::Deny,
        };
        let mut effects = vec![Effect::SaveWork];
        for thread in self.threads.values_mut().filter(|of| of.desk.project == id) {
            if thread.answered_of_folder(decision) {
                effects.extend(thread.hears(aside::News::Said));
            }
            if thread.parent.is_none() {
                effects.push(order(thread.id, Command::Trust(trust.clone())));
            }
        }
        effects
    }

    /// The user takes back what they said of the folder: they are asked again
    /// before the next process.
    pub(super) fn ask_again(&mut self, id: ProjectId) -> Vec<Effect> {
        let project = self.projects.iter_mut().find(|of| of.id == id);
        if project.and_then(|of| of.trust.take()).is_none() {
            return Vec::new();
        }
        self.commands.forget_in(id);
        vec![Effect::SaveWork]
    }
}
