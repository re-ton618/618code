//! What the models cost, as the agents list it. Most calls have their cost
//! with them; these are for those that do not, and tell what the cache
//! saved. No price is made up: a model that is on no list has none.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::pages::{Cost, Tokens, billionths};

/// What is kept for an hour costs this many times what is read: the lists
/// have only the price of keeping it for some minutes.
const FOR_AN_HOUR: f64 = 2.0;

/// Dollars for a million tokens of each kind.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Price {
    input: f64,
    output: f64,
    cached: f64,
    caching: f64,
}

/// The prices of a model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Listed {
    price: Price,
    /// What all of a call costs that reads more than this many tokens.
    above: Option<(u64, Price)>,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Prices {
    /// By `provider/id`. What an agent does not list any more stays: it was
    /// used.
    models: BTreeMap<String, Listed>,
    /// What the models are called, by their ids.
    names: BTreeMap<String, String>,
}

impl Prices {
    /// Takes in what `omp models --json` prints; whether anything is new.
    pub(super) fn read_omp(&mut self, printed: &str) -> bool {
        let told: Value = serde_json::from_str(printed)
            .inspect_err(|error| log::warn!("618code: the prices cannot be read: {error}"))
            .unwrap_or_default();
        let before = Self {
            models: self.models.clone(),
            names: self.names.clone(),
        };
        for model in told["models"].as_array().into_iter().flatten() {
            let long = &model["cost"]["longContext"];
            let above = long["inputThreshold"].as_u64().zip(price(long));
            if let Some(listed) = listed(&model["cost"], above) {
                self.put(model, listed);
            }
        }
        *self != before
    }

    /// Takes in the list that Pi keeps, of what OMP does not have.
    pub(super) fn read_pi(&mut self, home: &Path) {
        let Ok(kept) = fs::read(home.join(".pi/agent/models-store.json")) else {
            return;
        };
        let told: Value = serde_json::from_slice(&kept).unwrap_or_default();
        let providers = told.as_object().into_iter().flat_map(|all| all.values());
        let models = providers.flat_map(|of| of["models"].as_array().into_iter().flatten());
        for model in models {
            let long = &model["cost"]["tiers"][0];
            let above = long["inputTokensAbove"].as_u64().zip(price(long));
            if let Some(listed) = listed(&model["cost"], above)
                && !place(model).is_some_and(|place| self.models.contains_key(&place))
            {
                self.put(model, listed);
            }
        }
    }

    fn put(&mut self, model: &Value, listed: Listed) {
        if let (Some(place), Some(id)) = (place(model), model["id"].as_str()) {
            self.models.insert(place, listed);
            if let Some(name) = model["name"].as_str() {
                self.names.insert(id.to_owned(), name.to_owned());
            }
        }
    }

    /// What the model is called; one that no list has by the end of its id.
    pub(super) fn name<'a>(&'a self, id: &'a str) -> &'a str {
        let known = self.names.get(id).map(String::as_str);
        known.unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id))
    }

    /// What a call with these tokens costs, and what it would without a
    /// cache, by the list.
    pub(super) fn of(&self, provider: &str, id: &str, tokens: Tokens) -> Option<(Cost, u64)> {
        let listed = self.models.get(&format!("{provider}/{id}"))?;
        let price = match listed.above {
            Some((most, above)) if tokens.read() > most => above,
            _ => listed.price,
        };
        // Dollars for a million are millionths for one.
        let cost = |tokens: u64, price: f64| tokens as f64 * price / 1e6;
        let for_an_hour = tokens.for_an_hour.min(tokens.caching);
        let read = cost(tokens.input, price.input)
            + cost(tokens.cached, price.cached)
            + cost(tokens.caching - for_an_hour, price.caching)
            + cost(for_an_hour, price.input * FOR_AN_HOUR);
        let written = cost(tokens.output, price.output);
        Some((
            Cost {
                all: billionths(read + written),
                read: billionths(read),
            },
            billionths(cost(tokens.read(), price.input)),
        ))
    }
}

/// Under what the model is listed.
fn place(model: &Value) -> Option<String> {
    let provider = match model["provider"].as_str()? {
        // Pi's name for the models it runs through Claude Code.
        "claude-code" => "anthropic",
        provider => provider,
    };
    Some(format!("{provider}/{}", model["id"].as_str()?))
}

fn price(told: &Value) -> Option<Price> {
    Some(Price {
        input: told["input"].as_f64()?,
        output: told["output"].as_f64()?,
        cached: told["cacheRead"].as_f64().unwrap_or_default(),
        caching: told["cacheWrite"].as_f64().unwrap_or_default(),
    })
}

/// None where it says that the model costs nothing: that is how a price
/// that is not known is written.
fn listed(told: &Value, above: Option<(u64, Price)>) -> Option<Listed> {
    let price = price(told).filter(|price| price.input > 0.0 || price.output > 0.0)?;
    Some(Listed { price, above })
}
