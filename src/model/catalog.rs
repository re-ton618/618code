//! What each agent offers: the models that can be chosen; and what is left
//! of the providers' limits. A model goes by its selector, which is its
//! agent's name for it: another's means nothing to it.

use nsh_core::prelude::SharedString;

use super::pace::Pace;
use super::{Effect, Millis, Model, Outcome, Reach};
use crate::agent::{Agent, Effort, Offered, Usage};

/// What an agent has, and is.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Catalog {
    pub(crate) models: Vec<Offered>,
    /// The one the agent begins with by itself, and its effort.
    pub(crate) default: Option<(SharedString, Effort)>,
    /// The one that writes titles, and what the agent calls the role the user
    /// gave it for that; none where they gave none.
    pub(crate) small: Option<(SharedString, &'static str)>,
    /// The agent's own version.
    pub(crate) version: SharedString,
    /// Where the program is that runs.
    pub(crate) program: SharedString,
}

/// What is known of an agent.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Offers {
    pub(crate) catalog: Catalog,
    /// How far it is with asking for that.
    pub(crate) asked: Asked,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// In the order of [`Agent::ALL`].
    agents: [Offers; Agent::ALL.len()],
    /// What is used up of each provider's limits.
    pub(crate) usage: Vec<Usage>,
    /// At what pace that goes.
    pub(super) pace: Pace,
}

impl State {
    pub(crate) fn of(&self, agent: Agent) -> &Offers {
        &self.agents[agent as usize]
    }

    pub(crate) fn of_mut(&mut self, agent: Agent) -> &mut Offers {
        &mut self.agents[agent as usize]
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Asked {
    #[default]
    Waiting,
    Told,
    /// Why there are none.
    Failed(SharedString),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Told(Agent, Result<Catalog, SharedString>),
    UsageTold(Vec<Usage>),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Told(agent, Ok(catalog)) => {
            *model.offers.of_mut(agent) = Offers {
                catalog,
                asked: Asked::Told,
            };
            model.choose_models(agent).into()
        }
        // What is known already is still so.
        Message::Told(agent, Err(_)) if model.offers.of(agent).asked == Asked::Told => {
            Reach::Nothing.into()
        }
        Message::Told(agent, Err(why)) => {
            model.offers.of_mut(agent).asked = Asked::Failed(why);
            Reach::Model.into()
        }
        Message::UsageTold(usage) => {
            // That it is what it was tells of the pace too.
            model.offers.pace.told(now, &usage);
            if usage == model.offers.usage {
                return Reach::Nothing.into();
            }
            model.offers.usage = usage;
            Reach::Model.into()
        }
    }
}

impl State {
    /// The system's clock was set `by` this much later ([`super::clock`]).
    pub(super) fn clock_set(&mut self, by: Millis) {
        let windows = self.usage.iter_mut().flat_map(|of| &mut of.windows);
        for resets_at in windows.filter_map(|window| window.resets_at.as_mut()) {
            *resets_at -= by;
        }
        self.pace.clock_set(by);
    }
}

impl Model {
    /// What was to run the agent's own default is to run what that is, once
    /// it is known.
    pub(super) fn choose_models(&mut self, agent: Agent) -> Vec<Effect> {
        let Some((selector, effort)) = self.offers.of(agent).catalog.default.clone() else {
            return Vec::new();
        };
        let mut changed = false;
        let profiles = self.settings.profiles.iter_mut();
        let of_profiles = profiles.map(|of| (of.agent, &mut of.model, &mut of.effort));
        let threads = self.threads.values_mut();
        let setups = threads.map(|of| &mut of.desk.setup);
        let of_threads = setups.map(|of| (of.agent, &mut of.model, &mut of.effort));
        for (its_agent, model, its_effort) in of_profiles.chain(of_threads) {
            if its_agent == agent && model.is_empty() {
                model.clone_from(&selector);
                *its_effort = effort;
                changed = true;
            }
        }
        if changed {
            vec![Effect::SaveSettings, Effect::SaveWork]
        } else {
            Vec::new()
        }
    }
}

// Selects.

/// Whether one of the limits started over since it was told: what is known
/// of it is of the time before.
pub(crate) fn usage_is_past(model: &Model, now: Millis) -> bool {
    let mut windows = model.offers.usage.iter().flat_map(|of| &of.windows);
    windows.any(|window| window.resets_at.is_some_and(|at| at <= now))
}

/// The agents whose models can be looked at, for what is with `own`: that one,
/// and those that told theirs.
pub(crate) fn agents(model: &Model, own: Agent) -> Vec<Agent> {
    let told = |of: &Agent| model.offers.of(*of).asked == Asked::Told;
    let all = Agent::ALL.into_iter();
    all.filter(|of| *of == own || told(of)).collect()
}

pub(crate) fn offered<'a>(model: &'a Model, agent: Agent, selector: &str) -> Option<&'a Offered> {
    let models = &model.offers.of(agent).catalog.models;
    models.iter().find(|of| of.selector == *selector)
}

/// What the model is called; one that is not offered by the end of its
/// selector.
pub(crate) fn name(model: &Model, agent: Agent, selector: &str) -> SharedString {
    match offered(model, agent, selector) {
        Some(offered) => offered.name.clone(),
        None if selector.is_empty() => "Default model".into(),
        None => {
            let last = selector.rsplit('/').next().unwrap_or(selector);
            last.to_owned().into()
        }
    }
}

/// How long the model can think: anything, where that is not known.
pub(crate) fn efforts(model: &Model, agent: Agent, selector: &str) -> Vec<Effort> {
    match offered(model, agent, selector) {
        Some(offered) => offered.efforts.clone(),
        None => vec![Effort::Off, Effort::Low, Effort::Medium, Effort::High],
    }
}

/// `effort`, or the nearest to it that the model has.
pub(crate) fn effort_for(model: &Model, agent: Agent, selector: &str, effort: Effort) -> Effort {
    offered(model, agent, selector).map_or(effort, |of| effort.nearest(&of.efforts))
}
