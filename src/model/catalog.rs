//! What the agents offer: the models that can be chosen, and what is left
//! of their providers' limits.

use nsh_core::prelude::SharedString;

use super::{Effect, Millis, Model, Outcome, Reach};
use crate::agent::{Effort, Offered, Usage};

/// The models there are.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Catalog {
    pub(crate) models: Vec<Offered>,
    /// The one the agent begins with by itself, and its effort.
    pub(crate) default: Option<(SharedString, Effort)>,
    /// The agent's own version.
    pub(crate) version: SharedString,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) catalog: Catalog,
    /// How far it is with asking for them.
    pub(crate) asked: Asked,
    /// What is used up of each provider's limits.
    pub(crate) usage: Vec<Usage>,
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
    Told(Result<Catalog, SharedString>),
    UsageTold(Vec<Usage>),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Told(Ok(catalog)) => {
            model.offers.asked = Asked::Told;
            model.offers.catalog = catalog;
            model.choose_models().into()
        }
        // What is known already is still so.
        Message::Told(Err(_)) if model.offers.asked == Asked::Told => Reach::Nothing.into(),
        Message::Told(Err(why)) => {
            model.offers.asked = Asked::Failed(why);
            Reach::Model.into()
        }
        Message::UsageTold(usage) if usage == model.offers.usage => Reach::Nothing.into(),
        Message::UsageTold(usage) => {
            model.offers.usage = usage;
            Reach::Model.into()
        }
    }
}

impl Model {
    /// What was to run the agent's own default is to run what that is.
    fn choose_models(&mut self) -> Vec<Effect> {
        let Some((selector, effort)) = self.offers.catalog.default.clone() else {
            return Vec::new();
        };
        let mut changed = false;
        let profiles = self.settings.profiles.iter_mut();
        let of_profiles = profiles.map(|of| (&mut of.model, &mut of.effort));
        let threads = self.threads.values_mut();
        let of_threads = threads.map(|of| (&mut of.desk.setup.model, &mut of.desk.setup.effort));
        for (model, its_effort) in of_profiles.chain(of_threads) {
            if model.is_empty() {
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

pub(crate) fn offered<'a>(model: &'a Model, selector: &str) -> Option<&'a Offered> {
    let models = &model.offers.catalog.models;
    models.iter().find(|of| of.selector == *selector)
}

/// What the model is called; one that is not offered by the end of its
/// selector.
pub(crate) fn name(model: &Model, selector: &str) -> SharedString {
    match offered(model, selector) {
        Some(offered) => offered.name.clone(),
        None if selector.is_empty() => "Default model".into(),
        None => {
            let last = selector.rsplit('/').next().unwrap_or(selector);
            last.to_owned().into()
        }
    }
}

/// How long the model can think: anything, where that is not known.
pub(crate) fn efforts(model: &Model, selector: &str) -> Vec<Effort> {
    match offered(model, selector) {
        Some(offered) => offered.efforts.clone(),
        None => vec![Effort::Off, Effort::Low, Effort::Medium, Effort::High],
    }
}

/// `effort`, or the nearest to it that the model has.
pub(crate) fn effort_for(model: &Model, selector: &str, effort: Effort) -> Effort {
    offered(model, selector).map_or(effort, |of| effort.nearest(&of.efforts))
}
