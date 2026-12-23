//! What the app remembers between runs, through NSH's platform storage (a
//! file in the app's data directory on the desktops): its settings, the
//! layout of its windows, and its folders and threads. The conversations
//! are OMP's to keep.

use nsh_core::storage::Storage;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::agent::{Effort, Permission};
use crate::model::keybinds::{Base, Keybinds, Preset, STEPS};
use crate::model::saved::Work;
use crate::model::settings::{
    Profile, ProfileId, RunningSubagents, Settings, ToolDensity, WhileWorking,
};
use crate::model::windows::SavedLayout;
use crate::theme;

pub(crate) const SETTINGS_KEY: &str = "618code.settings.v1";
pub(crate) const LAYOUT_KEY: &str = "618code.layout.v1";
pub(crate) const WORK_KEY: &str = "618code.work.v1";

/// The settings that are kept. One added later takes its default, so
/// earlier saves keep loading.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedSettings {
    /// The slug of the theme.
    theme: String,
    working_composer: WhileWorking,
    tools: ToolDensity,
    subagents: RunningSubagents,
    preset: Preset,
    modifier: Base,
    step: u8,
    profiles: Vec<SavedProfile>,
    default_profile: u32,
    /// The slug of the editor.
    editor: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedProfile {
    id: u32,
    name: String,
    model: String,
    effort: Effort,
    permission: Permission,
}

pub(crate) fn load_settings() -> Settings {
    let defaults = Settings::default();
    let Some(saved) = load::<SavedSettings>(SETTINGS_KEY) else {
        return defaults;
    };
    let mut profiles: Vec<Profile> = saved
        .profiles
        .into_iter()
        .map(|of| Profile {
            id: ProfileId(of.id),
            name: of.name.into(),
            model: of.model.into(),
            effort: of.effort,
            permission: of.permission,
        })
        .collect();
    if profiles.is_empty() {
        profiles = defaults.profiles;
    }
    Settings {
        theme: theme::Id::from_slug(&saved.theme).unwrap_or_default(),
        composer: saved.working_composer,
        tools: saved.tools,
        subagents: saved.subagents,
        keybinds: Keybinds {
            preset: saved.preset,
            base: saved.modifier,
            step: if STEPS.contains(&saved.step) {
                saved.step
            } else {
                defaults.keybinds.step
            },
        },
        profiles,
        default_profile: ProfileId(saved.default_profile),
        editor: saved.editor.map(Into::into),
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
            subagents: settings.subagents,
            preset,
            modifier: base,
            step,
            profiles: settings
                .profiles
                .iter()
                .map(|of| SavedProfile {
                    id: of.id.0,
                    name: of.name.to_string(),
                    model: of.model.to_string(),
                    effort: of.effort,
                    permission: of.permission,
                })
                .collect(),
            default_profile: settings.default_profile.0,
            editor: settings.editor.as_ref().map(ToString::to_string),
        },
    );
}

pub(crate) fn load_layout() -> Option<SavedLayout> {
    load(LAYOUT_KEY)
}

pub(crate) fn save_layout(layout: &SavedLayout) {
    save(LAYOUT_KEY, layout);
}

pub(crate) fn load_work() -> Work {
    load(WORK_KEY).unwrap_or_default()
}

pub(crate) fn save_work(work: &Work) {
    save(WORK_KEY, work);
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
