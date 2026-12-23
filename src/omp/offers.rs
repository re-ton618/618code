//! What OMP offers and what is left of it: the models that can be chosen,
//! the one it begins with, and the providers' limits.

use nsh_core::prelude::SharedString;
use serde_json::Value;

use super::process::Programs;
use crate::agent::{Effort, Millis, Offered, Usage, UsageWindow};
use crate::model::catalog::Catalog;

/// Asks OMP for all it offers. It waits for the answers.
pub(crate) fn catalog(omp: &dyn Programs) -> Result<Answers, String> {
    let models = omp.ask(&["models", "--json"])?;
    // Neither is needed for the models to be of use.
    let roles = omp.ask(&["config", "get", "modelRoles", "--json"]);
    let version = omp.ask(&["--version"]);
    Ok(Answers {
        models,
        roles: roles.unwrap_or_default(),
        version: version.unwrap_or_default(),
    })
}

/// What OMP printed, which goes from one thread to another as it is.
pub(crate) struct Answers {
    models: String,
    roles: String,
    version: String,
}

impl Answers {
    pub(crate) fn read(&self) -> Result<Catalog, SharedString> {
        let models: Value = serde_json::from_str(&self.models)
            .map_err(|error| format!("OMP's models cannot be read: {error}"))?;
        let offered = models["models"].as_array().into_iter().flatten();
        let models: Vec<Offered> = offered.filter_map(offer).collect();
        let roles: Value = serde_json::from_str(&self.roles).unwrap_or_default();
        let default = roles["value"]["default"].as_str().and_then(|role| {
            // The effort is after the selector, which may have colons too.
            let (selector, effort) = match role.rsplit_once(':') {
                Some((selector, slug)) => match Effort::from_slug(slug) {
                    Some(effort) => (selector, Some(effort)),
                    None => (role, None),
                },
                None => (role, None),
            };
            let known = models.iter().find(|of| of.selector == *selector)?;
            Some((known.selector.clone(), effort.unwrap_or_default()))
        });
        Ok(Catalog {
            models,
            default,
            version: self
                .version
                .trim()
                .trim_start_matches("omp/")
                .to_owned()
                .into(),
        })
    }
}

fn offer(model: &Value) -> Option<Offered> {
    if model["kind"].as_str().is_some_and(|kind| kind != "chat") {
        return None;
    }
    let thinking = model["thinking"].as_array().into_iter().flatten();
    let efforts = thinking.filter_map(|slug| Effort::from_slug(slug.as_str()?));
    Some(Offered {
        selector: model["selector"].as_str()?.to_owned().into(),
        name: model["name"].as_str()?.to_owned().into(),
        provider: written(model["provider"].as_str()?),
        context: model["contextWindow"].as_u64().unwrap_or_default() as u32,
        efforts: [Effort::Off].into_iter().chain(efforts).collect(),
    })
}

/// What `omp usage --json` tells of the providers' limits. `epoch` is when
/// the app started, in milliseconds of the system's clock.
pub(crate) fn usage(printed: &str, epoch: Millis) -> Vec<Usage> {
    let told: Value = serde_json::from_str(printed)
        .inspect_err(|error| log::warn!("618code: the usage cannot be read: {error}"))
        .unwrap_or_default();
    let mut all: Vec<Usage> = Vec::new();
    for report in told["reports"].as_array().into_iter().flatten() {
        let limits = report["limits"].as_array().into_iter().flatten();
        let windows: Vec<UsageWindow> = limits
            .filter_map(|limit| {
                Some(UsageWindow {
                    label: limit["label"].as_str()?.to_owned().into(),
                    used: limit["amount"]["usedFraction"].as_f64()? as f32,
                    resets_at: limit["window"]["resetsAt"].as_i64().map(|at| at - epoch),
                })
            })
            .collect();
        let Some(provider) = report["provider"].as_str().filter(|_| !windows.is_empty()) else {
            continue;
        };
        let provider = written(provider);
        // One with several accounts has a report of each.
        match all.iter_mut().find(|known| known.provider == provider) {
            Some(known) => known.windows.extend(windows),
            None => all.push(Usage { provider, windows }),
        }
    }
    all
}

/// The name of a provider as it is written.
fn written(provider: &str) -> SharedString {
    let known = match provider {
        "openai" => "OpenAI",
        "openai-codex" => "OpenAI Codex",
        "google-gemini-cli" => "Gemini CLI",
        "github-copilot" => "GitHub Copilot",
        "openrouter" => "OpenRouter",
        "xai" => "xAI",
        _ => {
            let words = provider.split('-').map(|word| {
                let mut letters = word.chars();
                let first = letters.next().map(|first| first.to_ascii_uppercase());
                first.into_iter().chain(letters).collect::<String>()
            });
            return words.collect::<Vec<_>>().join(" ").into();
        }
    };
    known.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_has_the_models_and_the_one_omp_begins_with() {
        let answers = Answers {
            models: r#"{"models":[
                {"provider":"fireworks-ultra","kind":"chat","id":"a/b","selector":"fireworks-ultra/a/b",
                 "name":"DeepSeek","contextWindow":1048576,"thinking":["low","high","max"]},
                {"provider":"openai","kind":"image","id":"i","selector":"openai/i","name":"Image"}]}"#
                .to_owned(),
            roles: r#"{"value":{"default":"fireworks-ultra/a/b:high"}}"#.to_owned(),
            version: "omp/19.8.11\n".to_owned(),
        };
        let catalog = answers.read().unwrap();
        let [model] = &catalog.models[..] else {
            panic!("one can be talked to");
        };
        assert_eq!(model.provider.as_str(), "Fireworks Ultra");
        use Effort::{High, Low, Max, Off};
        assert_eq!(model.efforts, [Off, Low, High, Max]);
        assert_eq!(catalog.default, Some((model.selector.clone(), High)));
        assert_eq!(catalog.version.as_str(), "19.8.11");
    }

    #[test]
    fn a_limit_has_a_share_and_starts_over_in_the_apps_time() {
        let printed = r#"{"reports":[
            {"provider":"anthropic","limits":[
                {"label":"Claude 7 Day","window":{"resetsAt":5000},"amount":{"usedFraction":0.22}},
                {"label":"Odd","amount":{}}]},
            {"provider":"other","limits":[]}]}"#;
        let [usage] = &usage(printed, 2_000)[..] else {
            panic!("one has limits");
        };
        assert_eq!(usage.provider.as_str(), "Anthropic");
        let [window] = &usage.windows[..] else {
            panic!("one can be told");
        };
        assert_eq!(window.resets_at, Some(3_000));
        assert_eq!(window.used, 0.22);
        assert!(super::usage("nonsense", 0).is_empty());
    }
}
