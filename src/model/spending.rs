//! What a thread may cost ([`Limits`]): its agent keeps to that, and tells
//! when it comes to it. What the user is then told is kept with the thread,
//! as the agent keeps none of it, until the limits are others or it is put
//! away.
//!
//! At the limit no message goes out: what is sent waits, and goes out once the
//! thread may cost more.

use serde::{Deserialize, Serialize};

use super::thread::{Status, Thread};
use super::{Effect, Millis, Model, ThreadId};
use crate::agent::{Ability, Limits};

/// What a thread does that came to its limit.
const REACHED: &str = "Reached its spending limit";

/// What was told of the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CameTo {
    /// It cost as much as the user is to be told of.
    Warning,
    /// It cost as much as it may.
    Limit,
}

/// The same for the user, with the amounts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Told {
    Near { warn: f64, stop: Option<f64> },
    Reached { stop: f64 },
}

impl Thread {
    pub(super) fn came_to(&mut self, limit: CameTo) {
        if self.limit != Some(CameTo::Limit) {
            self.limit = Some(limit);
        }
    }

    /// When a turn ended that was stopped by `at`, as its agent has it.
    pub(super) fn limited_at(&self, at: Millis) -> Millis {
        let began = self.turn_began.unwrap_or(at);
        let mut limited = self.limited.iter().copied();
        limited
            .find(|ended| (began..at).contains(ended))
            .unwrap_or(at)
    }

    /// Whether the turn that ends never was one: the agent took no message in,
    /// as nothing may be asked of a model any more.
    pub(super) fn is_refused(&self) -> bool {
        self.limit == Some(CameTo::Limit) && self.not_taken.is_some()
    }

    /// The message waits, as if it was sent only now: the agent has nothing of
    /// it.
    pub(super) fn never_began(&mut self) {
        let Some(draft) = self.not_taken.take() else {
            return;
        };
        self.conversation.take_back_message();
        let message = self.number(draft);
        self.queue.insert(0, message);
        self.turn_began = None;
        self.waits_at_limit();
    }

    /// It needs the user before it can go on.
    pub(super) fn waits_at_limit(&mut self) {
        (self.status, self.doing) = (Status::Failed { seen: false }, REACHED.into());
    }

    /// The setup changes, and what was told of other limits with it.
    pub(super) fn limits_are(&mut self, limits: Limits) {
        if self.desk.setup.limits != limits {
            self.desk.setup.limits = limits;
            // It can go on, as far as is known.
            if self.limit.take() == Some(CameTo::Limit) && self.status.failed() {
                (self.status, self.doing) = (Status::Idle, "Idle".into());
            }
        }
    }
}

impl Model {
    /// The thread may cost this much from now on. What waited for that goes
    /// out.
    pub(super) fn limit(&mut self, now: Millis, id: ThreadId, limits: Limits) -> Vec<Effect> {
        let Some(thread) = self.threads.get_mut(&id) else {
            return Vec::new();
        };
        thread.limits_are(limits);
        let effect = self.go_on(now, id);
        effect.into_iter().chain([Effect::SaveWork]).collect()
    }

    /// The user read that the thread cost so much.
    pub(super) fn put_limit_away(&mut self, id: ThreadId) -> Vec<Effect> {
        let thread = self.threads.get_mut(&id);
        match thread.and_then(|of| of.limit.take_if(|limit| *limit == CameTo::Warning)) {
            Some(_) => vec![Effect::SaveWork],
            None => Vec::new(),
        }
    }
}

// Selects.

/// What the thread of a composer is to tell of its limits.
pub(crate) fn told(model: &Model, id: ThreadId) -> Option<Told> {
    let thread = model.threads.get(&id)?;
    let Limits { warn, stop } = thread.desk.setup.limits;
    match thread.limit? {
        CameTo::Warning => Some(Told::Near { warn: warn?, stop }),
        CameTo::Limit => Some(Told::Reached { stop: stop? }),
    }
}

/// What a thread that nothing was said in may cost; none where its agent
/// keeps to no limit.
pub(crate) fn limits(model: &Model, id: ThreadId) -> Option<Limits> {
    let setup = &model.desk(id)?.setup;
    setup
        .agent
        .can(Ability::SpendingLimit)
        .then_some(setup.limits)
}

#[cfg(test)]
mod tests;
