//! What OMP offers and what is left of it: the models that can be chosen,
//! the one it begins with, and the providers' limits.

use nsh_core::prelude::SharedString;
use serde_json::Value;

use super::process::Programs;
use crate::agent::{Effort, Millis, Offered, Usage, UsageWindow};
use crate::model::catalog::Catalog;

/// Asks OMP for all it offers. It waits for the answers.
pub(crate) fn catalog(omp: &dyn Programs) -> Result<Catalog, String> {
    let models = omp.ask(&["models", "--json"])?;
    // Neither is needed for the models to be of use.
    let roles = omp.ask(&["config", "get", "modelRoles", "--json"]);
    let version = omp.ask(&["--version"]);
    Answers {
        models,
        roles: roles.unwrap_or_default(),
        version: version.unwrap_or_default(),
    }
    .read()
}

/// What OMP printed.
struct Answers {
    models: String,
    roles: String,
    version: String,
}

impl Answers {
    fn read(&self) -> Result<Catalog, String> {
        let models: Value = serde_json::from_str(&self.models)
            .map_err(|error| format!("OMP's models cannot be read: {error}"))?;
        let offered = models["models"].as_array().into_iter().flatten();
        let models: Vec<Offered> = offered.filter_map(offer).collect();
        let roles: Value = serde_json::from_str(&self.roles).unwrap_or_default();
        let role = |role: &str| {
            let role = roles["value"][role].as_str()?;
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
        };
        let default = role("default");
        // In this order OMP looks for the one that writes a title.
        let small = ["tiny", "commit", "smol"]
            .into_iter()
            .find_map(|of| Some((role(of)?.0, of)));
        Ok(Catalog {
            default,
            small,
            models,
            version: self
                .version
                .trim()
                .trim_start_matches("omp/")
                .to_owned()
                .into(),
            program: SharedString::default(),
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
                let label = limit["label"].as_str()?;
                let lasts = limit["window"]["label"].as_str().unwrap_or(label);
                Some(UsageWindow {
                    label: label.to_owned().into(),
                    lasts: lasts.to_lowercase().into(),
                    models: models_of(report, limit),
                    used: limit["amount"]["usedFraction"].as_f64()? as f32,
                    resets_at: limit["window"]["resetsAt"].as_i64().map(|at| at - epoch),
                    length: limit["window"]["durationMs"].as_i64(),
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

/// What names the models that `limit` of `report` is for; none where it is
/// for all of them.
fn models_of(report: &Value, limit: &Value) -> Vec<SharedString> {
    let scope = &limit["scope"];
    // Elsewhere a tier is the plan the user pays for.
    let by_tier =
        ["anthropic", "openai-codex"].contains(&report["provider"].as_str().unwrap_or(""));
    let Some(tier) = scope["tier"].as_str().filter(|_| by_tier) else {
        let model = scope["modelId"].as_str();
        return model
            .map(|model| model.to_owned().into())
            .into_iter()
            .collect();
    };
    let mut models = vec![capital(tier).into()];
    // Either of these two counts against the other's limit while it has
    // none of its own.
    let other = match tier {
        "fable" => "mythos",
        "mythos" => "fable",
        _ => return models,
    };
    let mut limits = report["limits"].as_array().into_iter().flatten();
    if !limits.any(|limit| limit["scope"]["tier"] == other) {
        models.push(capital(other).into());
    }
    models
}

/// The word with a capital.
fn capital(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// The name of a provider as it is written.
pub(crate) fn written(provider: &str) -> SharedString {
    let known = match provider {
        "openai" => "OpenAI",
        "openai-codex" => "OpenAI Codex",
        "google-gemini-cli" => "Gemini CLI",
        "github-copilot" => "GitHub Copilot",
        "openrouter" => "OpenRouter",
        "xai" | "x-ai" => "xAI",
        "nvidia" => "NVIDIA",
        "assemblyai" => "AssemblyAI",
        "elevenlabs" => "ElevenLabs",
        _ => {
            let words = provider.split('-').map(capital);
            return words.collect::<Vec<_>>().join(" ").into();
        }
    };
    known.into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_catalog_has_the_models_and_the_one_omp_begins_with() {
        let answers = Answers {
            models: r#"{"models":[
                {"provider":"fireworks-ultra","kind":"chat","id":"a/b","selector":"fireworks-ultra/a/b",
                 "name":"DeepSeek","contextWindow":1048576,"thinking":["low","high","max"]},
                {"provider":"openai","kind":"image","id":"i","selector":"openai/i","name":"Image"}]}"#
                .to_owned(),
            roles: r#"{"value":{"default":"fireworks-ultra/a/b:high","tiny":"gone/a","commit":"fireworks-ultra/a/b","smol":"fireworks-ultra/a/b"}}"#.to_owned(),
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
        assert_eq!(catalog.small, Some((model.selector.clone(), "commit")));
        assert_eq!(catalog.version.as_str(), "19.8.11");
    }

    #[test]
    fn a_limit_has_a_share_and_starts_over_in_the_apps_time() {
        let printed = r#"{"reports":[
            {"provider":"anthropic","limits":[
                {"label":"Claude 7 Day","window":{"label":"7 Day","resetsAt":5000,"durationMs":604800000},"amount":{"usedFraction":0.22}},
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
        assert_eq!(window.length, Some(604_800_000));
        assert_eq!(window.lasts.as_str(), "7 day");
        assert_eq!(window.used, 0.22);
        assert!(super::usage("nonsense", 0).is_empty());
    }

    #[test]
    fn a_limit_is_for_all_models_or_for_those_of_its_tier() {
        let models = |provider: &str, scopes: Value| -> Vec<String> {
            let limits = scopes.as_array().unwrap().iter().map(|scope| {
                json!({ "label": "7 Day", "scope": scope, "amount": { "usedFraction": 0.2 } })
            });
            let limits: Vec<Value> = limits.collect();
            let printed = json!({ "reports": [{ "provider": provider, "limits": limits }] });
            let [usage] = &usage(&printed.to_string(), 0)[..] else {
                panic!("one has limits");
            };
            let windows = usage.windows.iter();
            windows.map(|window| window.models.join(" ")).collect()
        };
        let fable = json!([{ "shared": true }, { "tier": "fable" }]);
        assert_eq!(models("anthropic", fable), ["", "Fable Mythos"]);
        let both = json!([{ "tier": "fable" }, { "tier": "mythos" }]);
        assert_eq!(models("anthropic", both), ["Fable", "Mythos"]);
        let spark = json!([{ "tier": "spark", "modelId": "GPT-5.3-Codex-Spark", "shared": true }]);
        assert_eq!(models("openai-codex", spark), ["Spark"]);
        let plan = json!([{ "tier": "business" }, { "modelId": "gpt-5" }]);
        assert_eq!(models("github-copilot", plan), ["", "gpt-5"]);
    }
}
