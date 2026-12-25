//! What Pi offers: the models that can be chosen, and the one it begins with.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::commands::answers;
use crate::agent::{Effort, Offered};
use crate::model::catalog::Catalog;
use crate::omp::offers::written;
use crate::omp::process::Programs;

/// Asks Pi for all it offers. It waits for the answers.
pub(crate) fn catalog(pi: &dyn Programs) -> Result<Catalog, String> {
    // Not needed for the models to be of use.
    let version = pi.ask(&["--version"]).unwrap_or_default();
    let home = std::env::home_dir().unwrap_or_default();
    let asks = [
        json!({ "id": "state", "type": "get_state" }),
        json!({ "id": "models", "type": "get_available_models" }),
    ];
    let [state, models] = answers(pi, &home.to_string_lossy(), asks)?;
    let models = models["models"].as_array().into_iter().flatten();
    let models: Vec<Offered> = models.filter_map(offer).collect();
    if models.is_empty() {
        return Err("Pi has no key for any provider. Log in with pi in a terminal.".to_owned());
    }
    Ok(Catalog {
        default: runs(&state).filter(|(runs, _)| models.iter().any(|of| of.selector == *runs)),
        models,
        small: None,
        version: version.trim().to_owned().into(),
        program: SharedString::default(),
    })
}

/// The model a process runs by its `state`, and its effort; none where Pi has
/// none to run.
pub(super) fn runs(state: &Value) -> Option<(SharedString, Effort)> {
    let effort = state["thinkingLevel"].as_str().and_then(Effort::from_slug);
    let runs = selector(&state["model"])?;
    (runs != "unknown/unknown").then(|| (runs, effort.unwrap_or_default()))
}

fn selector(model: &Value) -> Option<SharedString> {
    let (provider, id) = (model["provider"].as_str()?, model["id"].as_str()?);
    Some(format!("{provider}/{id}").into())
}

fn offer(model: &Value) -> Option<Offered> {
    if model["type"].as_str().is_some_and(|kind| kind != "chat") {
        return None;
    }
    Some(Offered {
        selector: selector(model)?,
        name: model["name"].as_str()?.to_owned().into(),
        provider: written(model["provider"].as_str()?),
        context: model["contextWindow"].as_u64().unwrap_or_default() as u32,
        efforts: efforts(model),
    })
}

/// How long the model can think. Pi tells that in so many words only of the
/// one it runs: this is how it finds that out. What a model has no level for
/// is null, and the two highest are only where they are named.
fn efforts(model: &Value) -> Vec<Effort> {
    if model["reasoning"] != true {
        return vec![Effort::Off];
    }
    let levels = &model["thinkingLevelMap"];
    let has = |effort: &Effort| match levels.get(effort.slug()) {
        Some(level) => !level.is_null(),
        None => !matches!(effort, Effort::XHigh | Effort::Max),
    };
    Effort::ALL.into_iter().filter(has).collect()
}
