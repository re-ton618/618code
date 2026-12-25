//! What a thread may cost ([`Limits`]): its agent keeps to that, and tells
//! when it comes to it. What the user is then told is kept with the thread,
//! as the agent keeps none of it, until the limits are others or it is put
//! away.
//!
//! At the limit no message goes out: what is sent waits, and goes out once the
//! thread may cost more.

use serde::{Deserialize, Serialize};

use super::aside::News;
use super::conversation::{EntryId, EntryKind};
use super::thread::{Status, Thread};
use super::{Effect, Millis, Model, ThreadId};
use crate::agent::{Ability, Limits};

/// What a thread does that came to its limit.
pub(super) const REACHED: &str = "Reached its spending limit";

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
    Near {
        warn: f64,
        stop: Option<f64>,
    },
    /// `raise` is what would let it go on; none where that is more than a limit
    /// can be.
    Reached {
        stop: f64,
        raise: Option<f64>,
    },
}

/// The least and the most a limit can be, in dollars: less is no sum that is
/// told of, and more is none.
pub(crate) const LEAST: f64 = 0.000_1;
pub(crate) const MOST: f64 = 1_000_000.0;

/// The first doubling of the limit that is over what was spent.
fn raised(stop: f64, spent: Option<f64>) -> Option<f64> {
    let mut raise = 2.0 * stop.max(LEAST);
    while raise <= spent.unwrap_or_default() && raise <= MOST {
        raise *= 2.0;
    }
    (raise <= MOST).then_some(raise)
}

impl Thread {
    pub(super) fn came_to(&mut self, limit: CameTo) {
        if self.limit != Some(CameTo::Limit) {
            self.limit = Some(limit);
            self.came_to_limit += u32::from(limit == CameTo::Limit);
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

    /// Whether its process still runs with limits that are not chosen any more.
    pub(super) fn limits_moved(&self) -> bool {
        let given = self.runs_with.map(|(_, limits)| limits);
        given.is_some_and(|given| given != self.desk.setup.kept_to().1)
    }

    /// Its process sends no more: after the turn that this ends, if there is
    /// one. Where the user chose another limit since, the next process has
    /// that, and there is nothing to tell.
    pub(super) fn limit_reached(&mut self, at: Millis, spent: Option<f64>) -> Option<Effect> {
        let refused = self.status.in_turn() && self.not_taken.is_some();
        if refused {
            self.never_began();
        } else if self.status.in_turn() {
            self.limited.push(at);
            self.outgrew = self.limits_moved();
        }
        self.may_cost_no_more(spent)
    }

    /// The same where that ends no turn of it: a question on the side may come
    /// to the limit while one runs.
    pub(super) fn may_cost_no_more(&mut self, spent: Option<f64>) -> Option<Effect> {
        if self.limits_moved() {
            return None;
        }
        self.came_to(CameTo::Limit);
        self.cost = spent;
        if !self.status.in_turn() {
            self.waits_at_limit();
        }
        // It waits for the user from now on.
        self.hears(News::Needs)
    }

    /// The message waits, as if it was sent only now: the agent has nothing of
    /// it, and there was no turn.
    fn never_began(&mut self) {
        let Some(draft) = self.not_taken.take() else {
            return;
        };
        self.conversation.take_back_message();
        let message = self.number(draft);
        self.queue.insert(0, message);
        self.turn_began = None;
        self.turns_begun -= 1;
        (self.status, self.doing) = (Status::Idle, "Idle".into());
    }

    /// Whether its agent may take no message in, as it is at its limit.
    pub(super) fn may_be_refused(&self) -> bool {
        self.desk.setup.kept_to().1.stop.is_some()
    }

    pub(super) fn is_at_limit(&self) -> bool {
        self.limit == Some(CameTo::Limit)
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

/// What a thread cost in dollars, all in all, where all of it is there, and in
/// its last turn; none where no turn of it cost anything that is known.
pub(crate) fn cost(model: &Model, id: ThreadId) -> Option<(Option<f64>, f64)> {
    let conversation = &model.threads.get(&id)?.conversation;
    let costs = conversation
        .iter()
        .filter_map(|(_, entry)| match entry.kind {
            EntryKind::TurnEnd { spent, .. } => Some(spent.cost),
            _ => None,
        });
    let (all, last) = costs.fold((0.0, None), |(all, _), cost| (all + cost, Some(cost)));
    let is_whole = conversation.first() == EntryId(0);
    last.filter(|_| all > 0.0)
        .map(|last| (is_whole.then_some(all), last))
}

/// What the thread of a composer is to tell of its limits.
pub(crate) fn told(model: &Model, id: ThreadId) -> Option<Told> {
    let thread = model.threads.get(&id)?;
    let Limits { warn, stop } = thread.desk.setup.limits;
    match thread.limit? {
        CameTo::Warning => Some(Told::Near { warn: warn?, stop }),
        CameTo::Limit => {
            let stop = stop?;
            let raise = raised(stop, thread.cost);
            Some(Told::Reached { stop, raise })
        }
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
