//! What the app remembers between runs, through NSH's platform storage (a
//! file in the app's data directory on the desktops): its settings and the
//! layout of its windows. Nothing else is written to disk.

use nsh_core::storage::Storage;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::model::keybinds::{Base, Keybinds, Preset, STEPS};
use crate::model::settings::{Settings, ToolDensity, WhileWorking};
use crate::model::windows::SavedLayout;
use crate::theme;

pub(crate) const SETTINGS_KEY: &str = "618code.settings.v1";
pub(crate) const LAYOUT_KEY: &str = "618code.layout.v1";

/// The settings that are kept. One added later takes its default, so
/// earlier saves keep loading.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedSettings {
    /// The slug of the theme.
    theme: String,
    working_composer: WhileWorking,
    tools: ToolDensity,
    preset: Preset,
    modifier: Base,
    step: u8,
}

pub(crate) fn load_settings() -> Settings {
    let defaults = Settings::default();
    let Some(saved) = load::<SavedSettings>(SETTINGS_KEY) else {
        return defaults;
    };
    Settings {
        theme: theme::Id::from_slug(&saved.theme).unwrap_or_default(),
        composer: saved.working_composer,
        tools: saved.tools,
        keybinds: Keybinds {
            preset: saved.preset,
            base: saved.modifier,
            step: if STEPS.contains(&saved.step) {
                saved.step
            } else {
                defaults.keybinds.step
            },
        },
        ..defaults
    }
}

pub(crate) fn save_settings(settings: &Settings) {
    let Keybinds { preset, base, step } = settings.keybinds;
    save(
        SETTINGS_KEY,
        &SavedSettings {
            theme: settings.theme.slug().to_owned(),
            working_composer: settings.composer,
            tools: settings.tools,
            preset,
            modifier: base,
            step,
        },
    );
}

pub(crate) fn load_layout() -> Option<SavedLayout> {
    load(LAYOUT_KEY)
}

pub(crate) fn save_layout(layout: &SavedLayout) {
    save(LAYOUT_KEY, layout);
}

/// What is kept under `key`; none where there is nothing or it cannot be
/// read, which is logged.
fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    let contents = Storage::get_item(key)?;
    serde_json::from_str(&contents)
        .inspect_err(|error| log::warn!("618code: {key} is passed over: {error}"))
        .ok()
}

/// Keeps `value` under `key`. A failure is logged: the app carries on with
/// what it has in memory.
fn save<T: Serialize>(key: &str, value: &T) {
    let saved = serde_json::to_string(value)
        .map_err(|error| error.to_string())
        .and_then(|contents| Storage::set_item(key, contents).map_err(|error| error.to_string()));
    if let Err(error) = saved {
        log::warn!("618code: unable to save {key}: {error}");
    }
}
