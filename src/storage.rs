//! What the app remembers between runs, through NSH's platform storage (a
//! file in the app's data directory on the desktops): its settings, the
//! layout of its windows, its folders and threads, and the talk with Capri.
//! The conversations are their agents' to keep.

use nsh_core::storage::Storage;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::agent::{Agent, Effort, Limits, Millis, Permission};
use crate::model::bar::Bar;
use crate::model::capri::talk::Talk;
use crate::model::keybinds::{Base, Keybinds, Preset, STEPS};
use crate::model::saved::Work;
use crate::model::settings::{
    Alerts, Capri, FIRST_VOLUME, Figures, Profile, ProfileId, RunningSubagents, Sending, Server,
    Settings, ToolDensity, Voice, WhenClosed, WhileWorking,
};
use crate::model::windows::SavedLayout;
use crate::theme;

pub(crate) const SETTINGS_KEY: &str = "618code.settings.v1";
pub(crate) const LAYOUT_KEY: &str = "618code.layout.v1";
pub(crate) const WORK_KEY: &str = "618code.work.v1";
pub(crate) const TALK_KEY: &str = "618code.capri.v1";

/// The settings that are kept. One added later takes its default, so
/// earlier saves keep loading.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedSettings {
    /// The slug of the theme.
    theme: String,
    #[serde(default = "first_volume")]
    volume: u8,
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
    voice: SavedVoice,
    capri: SavedCapri,
    when_closed: WhenClosed,
    #[serde(default = "yes")]
    stay_awake: bool,
    alerts: Alerts,
    sending: Sending,
    figures: Figures,
    bar: SavedBar,
}

/// The items of the bar under the workspace, by what each is kept as.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedBar {
    order: Vec<String>,
    hidden: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedCapri {
    on: bool,
    /// The selector of her model.
    model: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct SavedVoice {
    on: bool,
    /// The selector of the engine.
    engine: String,
    language: String,
    microphone: String,
    server: Option<SavedServer>,
}

/// Without its key, which is OMP's to keep.
#[derive(Debug, Serialize, Deserialize)]
struct SavedServer {
    address: String,
    model: String,
    keyed: bool,
}

impl Default for SavedVoice {
    fn default() -> Self {
        Self::from(&Voice::default())
    }
}

impl From<&Voice> for SavedVoice {
    fn from(voice: &Voice) -> Self {
        Self {
            on: voice.on,
            engine: voice.engine.to_string(),
            language: voice.language.to_string(),
            microphone: voice.microphone.to_string(),
            server: voice.server.as_ref().map(|of| SavedServer {
                address: of.address.to_string(),
                model: of.model.to_string(),
                keyed: of.keyed,
            }),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedProfile {
    id: u32,
    name: String,
    model: String,
    effort: Effort,
    permission: Permission,
    #[serde(default)]
    agent: Agent,
    #[serde(default)]
    limits: Limits,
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
            agent: of.agent,
            model: of.model.into(),
            effort: of.effort,
            permission: of.permission,
            limits: of.limits,
        })
        .collect();
    if profiles.is_empty() {
        profiles = defaults.profiles;
    }
    Settings {
        theme: theme::Id::from_slug(&saved.theme).unwrap_or_default(),
        volume: saved.volume.min(100),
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
        voice: Voice {
            on: saved.voice.on,
            engine: saved.voice.engine.into(),
            language: saved.voice.language.into(),
            microphone: saved.voice.microphone.into(),
            server: saved.voice.server.map(|of| Server {
                address: of.address.into(),
                model: of.model.into(),
                keyed: of.keyed,
            }),
        },
        capri: Capri {
            on: saved.capri.on,
            model: saved.capri.model.into(),
        },
        when_closed: saved.when_closed,
        stay_awake: saved.stay_awake,
        alerts: saved.alerts,
        sending: saved.sending,
        figures: saved.figures,
        bar: Bar::kept(&saved.bar.order, &saved.bar.hidden),
    }
}

/// What was turned on before it could be kept.
const fn yes() -> bool {
    true
}

/// How loud the app is where no volume was kept.
const fn first_volume() -> u8 {
    FIRST_VOLUME
}

pub(crate) fn save_settings(settings: &Settings) {
    let Keybinds { preset, base, step } = settings.keybinds;
    let (order, hidden) = settings.bar.to_keep();
    save(
        SETTINGS_KEY,
        &SavedSettings {
            theme: settings.theme.slug().to_owned(),
            volume: settings.volume,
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
                    limits: of.limits,
                    agent: of.agent,
                })
                .collect(),
            default_profile: settings.default_profile.0,
            editor: settings.editor.as_ref().map(ToString::to_string),
            voice: SavedVoice::from(&settings.voice),
            capri: SavedCapri {
                on: settings.capri.on,
                model: settings.capri.model.to_string(),
            },
            when_closed: settings.when_closed,
            stay_awake: settings.stay_awake,
            alerts: settings.alerts,
            sending: settings.sending,
            figures: settings.figures,
            bar: SavedBar { order, hidden },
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

/// What the user and Capri said, for a run that started at `epoch`.
pub(crate) fn load_talk(epoch: Millis) -> Talk {
    Talk::restored(load(TALK_KEY).unwrap_or_default(), epoch)
}

pub(crate) fn save_talk(talk: &Talk, epoch: Millis) {
    save(TALK_KEY, &talk.saved(epoch));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::Figure;

    #[test]
    fn a_save_from_before_the_voice_begins_with_its_defaults() {
        let saved: SavedSettings = serde_json::from_str(r#"{"theme":"dark-modern"}"#).unwrap();
        assert!(saved.voice.on);
        assert_eq!(saved.voice.language, "en");
        assert!(saved.voice.server.is_none());
    }

    #[test]
    fn a_save_from_before_the_background_goes_on_and_keeps_awake() {
        let saved: SavedSettings = serde_json::from_str(r#"{"theme":"dark-modern"}"#).unwrap();
        assert_eq!(saved.when_closed, WhenClosed::GoOn);
        assert!(saved.stay_awake);
    }

    #[test]
    fn a_save_from_before_there_were_alerts_has_them_as_a_new_one() {
        let of = |saved: &str| serde_json::from_str::<SavedSettings>(saved).unwrap().alerts;
        assert_eq!(of(r#"{"theme":"dark-modern"}"#), Alerts::default());
        let one = of(r#"{"alerts":{"finished":true}}"#);
        assert!(one.finished && one.needs_you && one.finished_sound);
    }

    #[test]
    fn a_save_from_before_the_volume_is_as_loud_as_a_new_one() {
        for (saved, volume) in [(r#"{"theme":"dark-modern"}"#, 20), (r#"{"volume":0}"#, 0)] {
            let saved: SavedSettings = serde_json::from_str(saved).unwrap();
            assert_eq!(saved.volume, volume);
        }
    }

    #[test]
    fn a_save_from_before_the_figures_shows_what_a_new_one_does() {
        let saved: SavedSettings = serde_json::from_str(r#"{"theme":"dark-modern"}"#).unwrap();
        assert_eq!(saved.figures, Figures::default());
        let one = r#"{"figures":{"cost":false}}"#;
        let saved: SavedSettings = serde_json::from_str(one).unwrap();
        assert!(!saved.figures.show(Figure::Cost) && saved.figures.show(Figure::Speed));
    }

    #[test]
    fn a_profile_from_before_there_was_another_agent_is_omps() {
        let kept = r#"{"id":1,"name":"A","model":"","effort":"low","permission":"ask"}"#;
        let kept: SavedProfile = serde_json::from_str(kept).unwrap();
        assert_eq!(kept.agent, Agent::Omp);
    }
}
