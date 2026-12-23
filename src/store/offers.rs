//! What the agents offer and the limits of their providers, as the store
//! asks for them.

use std::time::Duration;

use nsh_core::prelude::*;

use super::Store;
use crate::model::Message;
use crate::model::catalog::{self, Message as OfferMessage};
use crate::omp::offers;

/// How long the providers' limits are not asked for again: that goes over
/// the network.
const USAGE_KEEPS: Duration = Duration::from_secs(60);

impl Store {
    /// Asks which models there are.
    pub(crate) fn ask_offers(&self) {
        let store = *self;
        let programs = self.programs.get();
        self.owner.run(|| {
            spawn(async move {
                let answers = blocking(move || offers::catalog(&*programs)).await;
                let told = match answers {
                    Ok(Ok(answers)) => answers.read(),
                    Ok(Err(why)) => Err(why.into()),
                    Err(error) => Err(error.to_string().into()),
                };
                store.dispatch(Message::Offers(OfferMessage::Told(told)));
            });
        });
    }

    /// Asks what is left of the providers' limits, unless it was just asked.
    pub(super) fn ask_usage(&self) {
        let now = nsh_core::time::now();
        let asked = self.usage_asked.get();
        if asked.is_some_and(|at| now.saturating_duration_since(at) < USAGE_KEEPS) {
            return;
        }
        self.usage_asked.replace(Some(now));
        let store = *self;
        let programs = self.programs.get();
        self.owner.run(|| {
            spawn(async move {
                let printed = blocking(move || programs.ask(&["usage", "--json"])).await;
                match printed {
                    Ok(Ok(printed)) => {
                        let usage = offers::usage(&printed, store.epoch);
                        store.dispatch(Message::Offers(OfferMessage::UsageTold(usage)));
                    }
                    Ok(Err(why)) => log::warn!("618code: the usage is not known: {why}"),
                    Err(error) => log::warn!("618code: the usage is not known: {error}"),
                }
            });
        });
    }

    /// Asks for the limits again once one of those known started over: no
    /// turn has to end for that.
    pub(super) fn renew_usage(&self) {
        let now = self.now();
        if self.peek(|model| catalog::usage_is_past(model, now)) {
            self.ask_usage();
        }
    }
}
