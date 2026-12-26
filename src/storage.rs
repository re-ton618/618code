//! What the app remembers between runs, through NSH's platform storage (a
//! file in the app's data directory on the desktops): its settings, the
//! layout of its windows, its folders and threads, the talk with Capri, and the
//! phones that may come in.
//! The conversations are their agents' to keep.
//!
//! A save that this build cannot read whole ([`crate::readable`]) is copied
//! before anything of it is lost ([`copies`]): a later one may have more use for
//! it.

mod copies;
mod large;

use nsh_core::prelude::SharedString;
use nsh_core::storage::Storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::{Agent, Effort, Limits, Millis, Permission};
use crate::model::bar::Bar;
use crate::model::capri::talk::Talk;
use crate::model::computer;
use crate::model::keybinds::{Base, Keybinds, Preset, STEPS};
use crate::model::saved::Work;
use crate::model::settings::{
    Alerts, Capri, FIRST_VOLUME, Figures, InTouch, Phones, Profile, ProfileId, RunningSubagents,
    Sending, Server, Settings, ToolDensity, Updates, Updating, Voice, WhenClosed, WhileWorking,
    next_profile,
};
use crate::model::windows::SavedLayout;
use crate::readable::{self, LeftOut, List, Readable};
use crate::remote::docs::Docs;
use crate::remote::pairing::Phone;
use crate::theme;

pub(crate) const SETTINGS_KEY: &str = "618code.settings.v1";
pub(crate) const LAYOUT_KEY: &str = "618code.layout.v1";
pub(crate) const WORK_KEY: &str = "618code.work.v1";
pub(crate) const TALK_KEY: &str = "618code.capri.v1";
/// On a phone: which computer it is paired with and what that is still to be
/// told, and the last that it told.
pub(crate) const COMPUTER_KEY: &str = "618code.computer.v1";
pub(crate) const COPY_KEY: &str = "618code.copy.v1";
pub(crate) const PHONES_KEY: &str = "618code.phones.v1";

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
    profiles: List<SavedProfile>,
    default_profile: u32,
    /// The slug of the editor.
    editor: Option<String>,
    #[serde(deserialize_with = "readable::fields")]
    voice: SavedVoice,
    #[serde(deserialize_with = "readable::fields")]
    capri: SavedCapri,
    when_closed: WhenClosed,
    #[serde(default = "yes")]
    stay_awake: bool,
    #[serde(deserialize_with = "readable::fields")]
    alerts: Alerts,
    sending: Sending,
    #[serde(default = "yes")]
    titles: bool,
    #[serde(deserialize_with = "readable::fields")]
    figures: Figures,
    #[serde(deserialize_with = "readable::fields")]
    bar: SavedBar,
    in_touch: InTouch,
    #[serde(deserialize_with = "readable::fields")]
    phones: SavedPhones,
    #[serde(deserialize_with = "readable::fields")]
    updates: SavedUpdates,
}

impl Readable for SavedSettings {}
impl Readable for SavedPhones {}
impl Readable for SavedUpdates {}
impl Readable for SavedVoice {}
impl Readable for SavedCapri {}
impl Readable for SavedBar {}
impl Readable for Alerts {}
impl Readable for Figures {}
impl Readable for Docs {}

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
    tells: bool,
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

/// How phones come in. Which may, is kept apart ([`PHONES_KEY`]).
#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct SavedPhones {
    on: bool,
    awake: bool,
    /// The address of the user's own.
    relay: String,
}

impl Default for SavedPhones {
    fn default() -> Self {
        Self::from(&Phones::default())
    }
}

impl From<&Phones> for SavedPhones {
    fn from(phones: &Phones) -> Self {
        Self {
            on: phones.on,
            awake: phones.awake,
            relay: phones.relay.to_string(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedUpdates {
    how: Updating,
    ignored: String,
}

/// The phones that are paired. One that cannot be read is to be paired again.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedPaired {
    paired: List<Phone>,
}

impl Readable for SavedPaired {}
impl Readable for Phone {
    const NEEDS: &'static [&'static str] = &["key", "name", "since"];
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedProfile {
    id: u32,
    name: String,
    model: String,
    #[serde(default)]
    effort: Effort,
    /// The least there is, where it is not known.
    #[serde(default)]
    permission: Permission,
    #[serde(default)]
    agent: Agent,
    #[serde(default)]
    limits: Limits,
}

impl Readable for SavedProfile {
    /// A thread is not to begin with another agent, nor without its limits.
    const NEEDS: &'static [&'static str] = &["id", "name", "model", "agent", "limits"];
    const GOES_ON: bool = true;
}

pub(crate) fn load_settings() -> Settings {
    let defaults = Settings::default();
    let (Some(saved), _) = load::<SavedSettings>(SETTINGS_KEY) else {
        return defaults;
    };
    // Of a theme or an item that is not known here nothing is kept.
    if (theme::Id::from_slug(&saved.theme).is_none() && !saved.theme.is_empty()
        || !Bar::knows(&saved.bar.order))
        && let Some(contents) = Storage::get_item(SETTINGS_KEY)
    {
        copies::add(SETTINGS_KEY, &contents);
    }
    let List {
        read: profiles,
        unread: unread_profiles,
    } = saved.profiles;
    let mut profiles: Vec<Profile> = profiles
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
        profiles[0].id = next_profile(std::iter::empty(), &unread_profiles);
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
        unread_profiles,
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
            tells: saved.capri.tells,
        },
        when_closed: saved.when_closed,
        stay_awake: saved.stay_awake,
        alerts: saved.alerts,
        sending: saved.sending,
        titles: saved.titles,
        figures: saved.figures,
        bar: Bar::kept(&saved.bar.order, &saved.bar.hidden),
        in_touch: saved.in_touch,
        phones: Phones {
            on: saved.phones.on,
            awake: saved.phones.awake,
            relay: saved.phones.relay.into(),
        },
        updates: Updates {
            how: saved.updates.how,
            ignored: saved.updates.ignored.into(),
        },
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

pub(crate) fn save_settings(settings: &Settings) -> Kept {
    let Keybinds { preset, base, step } = settings.keybinds;
    let (order, hidden) = settings.bar.to_keep();
    let profiles = settings.profiles.iter().map(|of| SavedProfile {
        id: of.id.0,
        name: of.name.to_string(),
        model: of.model.to_string(),
        effort: of.effort,
        permission: of.permission,
        limits: of.limits,
        agent: of.agent,
    });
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
            profiles: List {
                read: profiles.collect(),
                unread: settings.unread_profiles.clone(),
            },
            default_profile: settings.default_profile.0,
            editor: settings.editor.as_ref().map(ToString::to_string),
            voice: SavedVoice::from(&settings.voice),
            capri: SavedCapri {
                on: settings.capri.on,
                model: settings.capri.model.to_string(),
                tells: settings.capri.tells,
            },
            when_closed: settings.when_closed,
            stay_awake: settings.stay_awake,
            alerts: settings.alerts,
            sending: settings.sending,
            titles: settings.titles,
            figures: settings.figures,
            bar: SavedBar { order, hidden },
            in_touch: settings.in_touch,
            phones: SavedPhones::from(&settings.phones),
            updates: SavedUpdates {
                how: settings.updates.how,
                ignored: settings.updates.ignored.to_string(),
            },
        },
    )
}

pub(crate) fn load_layout() -> Option<SavedLayout> {
    load(LAYOUT_KEY).0
}

pub(crate) fn save_layout(layout: &SavedLayout) -> Kept {
    save(LAYOUT_KEY, layout)
}

pub(crate) fn load_work() -> Work {
    let (work, left_out) = load(WORK_KEY);
    let Some(mut work) = work else {
        return Work::default();
    };
    if left_out == LeftOut::Nothing
        && let Some(save) = Storage::get_item(WORK_KEY)
    {
        large::tidy(&save, copies::all);
    }
    large::fetch(&mut work);
    work
}

pub(crate) fn save_work(mut work: Work) -> Kept {
    let put_away = large::put_away(&mut work);
    save(WORK_KEY, &work)?;
    put_away.map_err(|error| {
        log::warn!("618code: unable to keep a long text: {error}");
        format!("A long text in a message box will not be there after a restart. {error}").into()
    })
}

/// What the user and Capri said, for a run that started at `epoch`.
pub(crate) fn load_talk(epoch: Millis) -> Talk {
    Talk::restored(load(TALK_KEY).0.unwrap_or_default(), epoch)
}

pub(crate) fn save_talk(talk: &Talk, epoch: Millis) -> Kept {
    save(TALK_KEY, &talk.saved(epoch))
}

pub(crate) fn load_computer() -> computer::Kept {
    load(COMPUTER_KEY).0.unwrap_or_default()
}

pub(crate) fn save_computer(kept: &computer::Kept) -> Kept {
    save(COMPUTER_KEY, kept)
}

pub(crate) fn load_copy() -> Docs {
    load(COPY_KEY).0.unwrap_or_default()
}

pub(crate) fn save_copy(copy: &Docs) -> Kept {
    save(COPY_KEY, copy)
}

/// The phone is to know nothing of the computer any more.
pub(crate) fn forget_computer() {
    Storage::remove_item(COMPUTER_KEY);
    Storage::remove_item(COPY_KEY);
}

pub(crate) fn load_phones() -> Vec<Phone> {
    let saved: SavedPaired = load(PHONES_KEY).0.unwrap_or_default();
    saved.paired.read
}

pub(crate) fn save_phones(paired: &[Phone]) -> Kept {
    let paired = paired.to_vec().into();
    save(PHONES_KEY, &SavedPaired { paired })
}

/// As much as can be read of what is kept under `key`, none where there is
/// nothing, and what was left out of it. What would be lost is copied: the next
/// save is written over it.
fn load<T: Readable>(key: &str) -> (Option<T>, LeftOut) {
    let Some(contents) = Storage::get_item(key) else {
        return (None, LeftOut::Nothing);
    };
    let (read, left_out) = readable::watched(|| {
        // Mostly it can be read whole.
        serde_json::from_str(&contents).map(Some).or_else(|_| {
            let saved: Value = serde_json::from_str(&contents)?;
            Ok::<_, serde_json::Error>(readable::read(&saved))
        })
    });
    let read = read.unwrap_or_else(|error| {
        log::warn!("618code: {key} is passed over: {error}");
        None
    });
    let left_out = if read.is_some() {
        left_out
    } else {
        LeftOut::Lost
    };
    if left_out == LeftOut::Lost {
        copies::add(key, &contents);
    }
    (read, left_out)
}

/// Whether something is there after a restart, or what the user is told.
pub(crate) type Kept = Result<(), SharedString>;

/// Keeps `value` under `key`.
fn save<T: Serialize>(key: &str, value: &T) -> Kept {
    let saved = serde_json::to_string(value)
        .map_err(|error| error.to_string())
        .and_then(|contents| Storage::set_item(key, contents).map_err(|error| error.to_string()));
    saved.map_err(|error| {
        log::warn!("618code: unable to save {key}: {error}");
        "The storage of 618code is full: what changes now will not be there after a restart.".into()
    })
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
        assert!(saved.stay_awake && saved.titles);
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
    fn a_setting_that_a_later_version_wrote_takes_no_other_with_it() {
        let saved = SavedSettings {
            theme: "dark-modern".into(),
            volume: 55,
            ..SavedSettings::default()
        };
        let saved = serde_json::to_value(&saved).unwrap();
        for field in saved.as_object().unwrap().keys() {
            let mut saved = saved.clone();
            saved[field] = serde_json::json!([[1]]);
            let read: SavedSettings = readable::read(&saved).unwrap();
            let volume = if field == "volume" { FIRST_VOLUME } else { 55 };
            assert_eq!(read.volume, volume, "{field}");
            assert_eq!(read.theme.is_empty(), field == "theme");
        }
    }

    #[test]
    fn a_profile_from_before_there_was_another_agent_is_omps() {
        let kept = r#"{"id":1,"name":"A","model":"","effort":"low","permission":"ask"}"#;
        let kept: SavedProfile = serde_json::from_str(kept).unwrap();
        assert_eq!(kept.agent, Agent::Omp);
    }
}
