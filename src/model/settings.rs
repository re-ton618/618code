//! What the user set, all of which is kept for the next run
//! ([`crate::storage`]).

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::bar::{self, Bar};
use super::keybinds::{self, Keybinds};
use super::news::Kind as News;
use super::voice::engines::Task;
use super::{Effect, Millis, Model, Outcome, Reach};
use crate::agent::{Agent, Effort, Limits, Permission};
use crate::readable::{Unread, number};
use crate::remote::Side;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ProfileId(pub(crate) u32);

impl Agent {
    /// What it may do where `other` was to do it with `permission`: the same,
    /// or its first where that is none of its own. Nobody chose what was the
    /// only one there: it goes no further.
    pub(super) fn permission_after(self, other: Self, permission: Permission) -> Permission {
        let chosen = other.why_no_others().is_none();
        let offered = self.permissions();
        if chosen && offered.contains(&permission) {
            permission
        } else {
            offered[0]
        }
    }
}

/// How a thread begins: with which agent and model, and how that is to work.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    pub(crate) id: ProfileId,
    pub(crate) name: SharedString,
    pub(crate) agent: Agent,
    /// The model's selector; empty for the agent's own default, until that
    /// is known.
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
    pub(crate) limits: Limits,
}

impl Profile {
    /// It is run by `agent` from now on, with the model that begins with by
    /// itself: one of another agent's means nothing to it. Called after the
    /// one before, it is called after this one.
    pub(crate) fn give_to(&mut self, agent: Agent) {
        if agent == self.agent {
            return;
        }
        self.permission = agent.permission_after(self.agent, self.permission);
        if self.name == *self.agent.name() {
            self.name = agent.name().into();
        }
        self.agent = agent;
        self.model = SharedString::default();
    }
}

/// How a tab's composer is while its thread works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum WhileWorking {
    /// One line of what goes on, until it is pointed at or typed in.
    #[default]
    Compact,
    /// As it is at rest.
    Full,
}

impl WhileWorking {
    pub(crate) const ALL: [Self; 2] = [Self::Compact, Self::Full];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact while working",
            Self::Full => "Always full size",
        }
    }
}

/// How the calls of tools show before they are pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ToolDensity {
    /// A row each.
    #[default]
    Folded,
    /// With what they printed or changed.
    Unfolded,
}

impl ToolDensity {
    pub(crate) const ALL: [Self; 2] = [Self::Folded, Self::Unfolded];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Folded => "Collapsed",
            Self::Unfolded => "Expanded",
        }
    }
}

/// What becomes of the subagents of a thread that is to go on with another
/// permission. That takes a new process, and they end with the old one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RunningSubagents {
    /// The next message waits for them.
    #[default]
    Finish,
    End,
}

impl RunningSubagents {
    pub(crate) const ALL: [Self; 2] = [Self::Finish, Self::End];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Finish => "Wait for them",
            Self::End => "End them",
        }
    }
}

/// What becomes of the app as its main window closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum WhenClosed {
    /// It goes on without a window ([`super::background`]).
    #[default]
    GoOn,
    /// The user is asked each time.
    Ask,
    Quit,
}

impl WhenClosed {
    pub(crate) const ALL: [Self; 3] = [Self::GoOn, Self::Ask, Self::Quit];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::GoOn => "Keep running",
            Self::Ask => "Ask",
            Self::Quit => "Quit",
        }
    }
}

/// What becomes of a message to a thread that works ([`super::steering`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Sending {
    /// It goes into the turn that runs, where the agent can take it.
    #[default]
    Steer,
    /// It goes out after it.
    Queue,
}

impl Sending {
    pub(crate) const ALL: [Self; 2] = [Self::Steer, Self::Queue];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Steer => "Steer",
            Self::Queue => "Queue",
        }
    }
}

/// A figure under an answer, or a few that go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Figure {
    /// When the turn ended.
    Time,
    /// Those the model was given, wrote and had in its cache.
    Tokens,
    Cost,
    /// The tokens it wrote in a second ([`crate::speed`]).
    Speed,
    /// How long its first token took.
    First,
}

impl Figure {
    pub(crate) const ALL: [Self; 5] = [
        Self::Time,
        Self::Tokens,
        Self::Cost,
        Self::Speed,
        Self::First,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Tokens => "Tokens",
            Self::Cost => "Cost",
            Self::Speed => "Speed",
            Self::First => "First token",
        }
    }
}

/// Which of them show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Figures {
    time: bool,
    tokens: bool,
    cost: bool,
    speed: bool,
    first: bool,
}

impl Default for Figures {
    fn default() -> Self {
        Self {
            time: true,
            tokens: true,
            cost: true,
            speed: true,
            first: false,
        }
    }
}

impl Figures {
    pub(crate) const fn show(self, figure: Figure) -> bool {
        match figure {
            Figure::Time => self.time,
            Figure::Tokens => self.tokens,
            Figure::Cost => self.cost,
            Figure::Speed => self.speed,
            Figure::First => self.first,
        }
    }

    const fn set(&mut self, figure: Figure, shown: bool) {
        *match figure {
            Figure::Time => &mut self.time,
            Figure::Tokens => &mut self.tokens,
            Figure::Cost => &mut self.cost,
            Figure::Speed => &mut self.speed,
            Figure::First => &mut self.first,
        } = shown;
    }
}

/// For how long a phone stays in touch with the computer, once the user looks at
/// something else: only while it does is the user told what is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum InTouch {
    /// For as long as an agent is at work.
    #[default]
    WhileWorking,
    Always,
    /// Not at all.
    WhileOpen,
}

impl InTouch {
    pub(crate) const ALL: [Self; 3] = [Self::WhileWorking, Self::Always, Self::WhileOpen];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::WhileWorking => "While agents work",
            Self::Always => "Always",
            Self::WhileOpen => "Only while open",
        }
    }
}

/// What becomes of a newer release of the app ([`super::updates`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Updates {
    pub(crate) how: Updating,
    /// The version the user does not want to be told of again.
    pub(crate) ignored: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Updating {
    /// It comes, and takes the app's place as that quits. A phone is only told
    /// of it.
    #[default]
    ByItself,
    /// The user is told, and has it come.
    Asks,
    /// It is not looked for.
    Never,
}

impl Updating {
    pub(crate) const ALL: [Self; 3] = [Self::ByItself, Self::Asks, Self::Never];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::ByItself => "By itself",
            Self::Asks => "Ask first",
            Self::Never => "Never",
        }
    }
}

/// The language of [`Voice`] that is found out.
pub(crate) const ANY_LANGUAGE: &str = "auto";

/// How the user speaks to the app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Voice {
    /// The message box has the microphone.
    pub(crate) on: bool,
    /// The selector of what turns speech into text; empty until chosen.
    pub(crate) engine: SharedString,
    /// The language's code, or [`ANY_LANGUAGE`].
    pub(crate) language: SharedString,
    /// The system's name of it; empty for its default.
    pub(crate) microphone: SharedString,
    pub(crate) server: Option<Server>,
}

/// A server of the user's own that turns speech into text, over OpenAI's
/// protocol. Its key is OMP's to keep.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Server {
    /// As far as the protocol's own paths: `http://localhost:8080/v1`.
    pub(crate) address: SharedString,
    pub(crate) model: SharedString,
    /// OMP has a key for it.
    pub(crate) keyed: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            on: true,
            engine: SharedString::default(),
            language: "en".into(),
            microphone: SharedString::default(),
            server: None,
        }
    }
}

/// Whom the user asks what the threads are up to ([`super::capri`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Capri {
    pub(crate) on: bool,
    /// The selector of the model she thinks with; empty for a profile's
    /// ([`super::capri::lends`]).
    pub(crate) model: SharedString,
    /// She tells of threads that finished without being asked.
    pub(crate) tells: bool,
}

/// How the user's phones reach the app ([`super::phones`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Phones {
    /// Those that are paired may come in, and one more may be.
    pub(crate) on: bool,
    /// The computer does not go to sleep while one is paired.
    pub(crate) awake: bool,
    /// The address of the user's own relay; empty for the public ones.
    pub(crate) relay: SharedString,
}

impl Default for Phones {
    fn default() -> Self {
        Self {
            on: true,
            awake: true,
            relay: SharedString::default(),
        }
    }
}

/// What tells the user what is new in the threads ([`super::news`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Alerts {
    /// The kinds the system shows a notification of.
    pub(crate) needs_you: bool,
    pub(crate) failed: bool,
    pub(crate) finished: bool,
    /// The two sounds.
    pub(crate) needs_you_sound: bool,
    pub(crate) finished_sound: bool,
}

impl Default for Alerts {
    fn default() -> Self {
        Self {
            needs_you: true,
            failed: true,
            // Who has only a phone at hand looks at nothing else meanwhile.
            finished: Side::of_this_app() == Side::Phone,
            needs_you_sound: true,
            finished_sound: true,
        }
    }
}

impl Alerts {
    pub(crate) const fn notifies(self, of: News) -> bool {
        match of {
            News::NeedsYou => self.needs_you,
            News::Failed => self.failed,
            News::Finished => self.finished,
        }
    }

    /// One that failed sounds as one that needs the user: it does.
    pub(crate) const fn sounds(self, of: News) -> bool {
        match of {
            News::NeedsYou | News::Failed => self.needs_you_sound,
            News::Finished => self.finished_sound,
        }
    }
}

/// [`Settings::volume`] until another is chosen.
pub(crate) const FIRST_VOLUME: u8 = 20;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub(crate) theme: theme::Id,
    /// How loud all the app plays is, in percent. The system's volume and
    /// other apps' are not the app's to change.
    pub(crate) volume: u8,
    pub(crate) composer: WhileWorking,
    pub(crate) tools: ToolDensity,
    pub(crate) subagents: RunningSubagents,
    pub(crate) keybinds: Keybinds,
    /// One at least.
    pub(crate) profiles: Vec<Profile>,
    /// Those that only a later version of the app can read, as they were kept.
    pub(crate) unread_profiles: Unread,
    /// The profile a thread begins with unless another is picked.
    pub(crate) default_profile: ProfileId,
    /// The slug of the editor that was chosen; none for the preferred one.
    pub(crate) editor: Option<SharedString>,
    pub(crate) voice: Voice,
    pub(crate) capri: Capri,
    pub(crate) when_closed: WhenClosed,
    /// The computer does not go to sleep while an agent works.
    pub(crate) stay_awake: bool,
    pub(crate) alerts: Alerts,
    pub(crate) sending: Sending,
    /// A model writes the threads' titles ([`super::thread::Thread::wants_title`]).
    pub(crate) titles: bool,
    /// What is told under an answer.
    pub(crate) figures: Figures,
    /// What the bar under the workspace has.
    pub(crate) bar: Bar,
    /// A phone's alone.
    pub(crate) in_touch: InTouch,
    pub(crate) phones: Phones,
    pub(crate) updates: Updates,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: theme::Id::default(),
            volume: FIRST_VOLUME,
            composer: WhileWorking::default(),
            tools: ToolDensity::default(),
            subagents: RunningSubagents::default(),
            keybinds: Keybinds::default(),
            profiles: vec![Profile {
                id: ProfileId(0),
                name: Agent::default().name().into(),
                agent: Agent::default(),
                model: SharedString::default(),
                effort: Effort::default(),
                permission: Permission::default(),
                limits: Limits::default(),
            }],
            unread_profiles: Vec::new(),
            default_profile: ProfileId(0),
            editor: None,
            voice: Voice::default(),
            capri: Capri::default(),
            when_closed: WhenClosed::default(),
            stay_awake: true,
            alerts: Alerts::default(),
            sending: Sending::default(),
            titles: true,
            figures: Figures::default(),
            bar: Bar::default(),
            in_touch: InTouch::default(),
            phones: Phones::default(),
            updates: Updates::default(),
        }
    }
}

/// The number of the next profile, where these are `used`.
pub(crate) fn next_profile(used: impl Iterator<Item = u32>, unread: &Unread) -> ProfileId {
    let unread = unread.iter().filter_map(|(_, of)| number(of, "id"));
    let last = used.chain(unread).max();
    ProfileId(last.map_or(0, |last| last + 1))
}

impl Settings {
    pub(crate) fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// The first that is run by `agent`.
    pub(crate) fn profile_with(&self, agent: Agent) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.agent == agent)
    }

    pub(crate) fn default_profile(&self) -> &Profile {
        self.profile(self.default_profile)
            .unwrap_or(&self.profiles[0])
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    ThemeChosen(theme::Id),
    VolumeChosen(u8),
    ComposerChosen(WhileWorking),
    ToolsChosen(ToolDensity),
    SubagentsChosen(RunningSubagents),
    Keybinds(keybinds::Change),
    /// The profile of this id is to be as given.
    ProfileChanged(Profile),
    DefaultProfileChosen(ProfileId),
    /// There is to be one more, like the default one.
    ProfileAdded,
    /// The profile is to go. The last one stays.
    ProfileRemoved(ProfileId),
    /// The microphone in the message box is to be shown, or not.
    VoiceTurned(bool),
    LanguageChosen(SharedString),
    /// The microphone of this name, or the default for none.
    MicrophoneChosen(SharedString),
    /// Capri is to be there, or not.
    CapriTurned(bool),
    /// The model she thinks with.
    CapriModelChosen(SharedString),
    WhenClosedChosen(WhenClosed),
    StayAwakeChosen(bool),
    AlertsChosen(Alerts),
    InTouchChosen(InTouch),
    SendingChosen(Sending),
    /// A model is to write the threads' titles, or not.
    TitlesTurned(bool),
    /// This is to show under an answer, or not.
    FigureTurned(Figure, bool),
    BarChanged(bar::Change),
    /// Capri is to tell of finished threads by herself, or not.
    CapriTellsChosen(bool),
    /// Phones may come in, or not.
    PhonesTurned(bool),
    PhonesAwakeChosen(bool),
    /// The relay at this address, or the public ones for none.
    PhonesRelayChosen(SharedString),
    UpdatingChosen(Updating),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let settings = &mut model.settings;
    let effects = match message {
        Message::ThemeChosen(id) if id == settings.theme => return Reach::Nothing.into(),
        Message::ThemeChosen(id) => {
            settings.theme = id;
            vec![Effect::ApplyTheme(id), Effect::SaveSettings]
        }
        Message::VolumeChosen(volume) => {
            settings.volume = volume.min(100);
            vec![Effect::SaveSettings]
        }
        Message::ComposerChosen(composer) => {
            settings.composer = composer;
            vec![Effect::SaveSettings]
        }
        Message::ToolsChosen(density) => {
            settings.tools = density;
            vec![Effect::SaveSettings]
        }
        Message::SubagentsChosen(running) => {
            settings.subagents = running;
            let ids: Vec<_> = model.threads.keys().copied().collect();
            let go_on = ids.into_iter().filter_map(|id| model.go_on(now, id));
            let mut effects: Vec<_> = go_on.collect();
            effects.extend([Effect::SaveSettings, Effect::SaveWork]);
            effects
        }
        Message::Keybinds(change) => {
            settings.keybinds.update(change);
            vec![Effect::SaveSettings]
        }
        Message::ProfileChanged(profile) => {
            let Some(kept) = settings.profiles.iter_mut().find(|of| of.id == profile.id) else {
                return Reach::Nothing.into();
            };
            let agent = profile.agent;
            *kept = profile;
            let mut effects = model.choose_models(agent);
            effects.push(Effect::SaveSettings);
            effects
        }
        Message::DefaultProfileChosen(id) => {
            if settings.profile(id).is_some() {
                settings.default_profile = id;
            }
            vec![Effect::SaveSettings]
        }
        Message::ProfileAdded => {
            // One that is gone may still be told of by its threads.
            let last = settings.profiles.iter().map(|of| of.id.0);
            let used = model.threads.values().map(|of| of.desk.setup.profile.0);
            let id = next_profile(last.chain(used), &settings.unread_profiles);
            let profile = Profile {
                id,
                name: format!("Profile {}", settings.profiles.len() + 1).into(),
                ..settings.default_profile().clone()
            };
            settings.profiles.push(profile);
            vec![Effect::SaveSettings]
        }
        Message::ProfileRemoved(id) => {
            if settings.profiles.len() > 1 {
                settings.profiles.retain(|profile| profile.id != id);
            }
            if settings.default_profile == id {
                settings.default_profile = settings.profiles[0].id;
            }
            vec![Effect::SaveSettings]
        }
        Message::VoiceTurned(on) => {
            settings.voice.on = on;
            vec![Effect::SaveSettings]
        }
        Message::LanguageChosen(language) => {
            settings.voice.language = language;
            vec![Effect::SaveSettings]
        }
        Message::MicrophoneChosen(microphone) => {
            settings.voice.microphone = microphone;
            vec![Effect::SaveSettings]
        }
        Message::CapriTurned(on) => {
            settings.capri.on = on;
            let mut effects = vec![Effect::SaveSettings];
            // Without a microphone in the message box nobody asked yet.
            if on {
                effects.extend([Task::List, Task::ListMicrophones].map(Effect::from));
            }
            effects
        }
        Message::CapriModelChosen(model) => {
            settings.capri.model = model;
            vec![Effect::SaveSettings]
        }
        Message::WhenClosedChosen(of) => {
            settings.when_closed = of;
            vec![Effect::SaveSettings]
        }
        Message::StayAwakeChosen(on) => {
            settings.stay_awake = on;
            vec![Effect::SaveSettings]
        }
        Message::AlertsChosen(alerts) => {
            settings.alerts = alerts;
            vec![Effect::SaveSettings]
        }
        Message::InTouchChosen(of) => {
            settings.in_touch = of;
            vec![Effect::SaveSettings]
        }
        Message::SendingChosen(sending) => {
            settings.sending = sending;
            vec![Effect::SaveSettings]
        }
        Message::TitlesTurned(on) => {
            settings.titles = on;
            vec![Effect::SaveSettings]
        }
        Message::FigureTurned(figure, shown) => {
            settings.figures.set(figure, shown);
            vec![Effect::SaveSettings]
        }
        Message::BarChanged(change) => return bar::update(settings, change),
        Message::CapriTellsChosen(tells) => {
            settings.capri.tells = tells;
            vec![Effect::SaveSettings]
        }
        Message::PhonesTurned(on) => {
            settings.phones.on = on;
            model.phones.turned(now);
            vec![Effect::SaveSettings]
        }
        Message::PhonesAwakeChosen(awake) => {
            settings.phones.awake = awake;
            vec![Effect::SaveSettings]
        }
        Message::PhonesRelayChosen(relay) => {
            settings.phones.relay = relay;
            vec![Effect::SaveSettings]
        }
        Message::UpdatingChosen(how) => {
            settings.updates.how = how;
            let mut effects = model.updating_chosen();
            effects.push(Effect::SaveSettings);
            effects
        }
    };
    effects.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::thread::Setup;
    use crate::model::{Message as ModelMessage, WindowId, select, update};

    #[test]
    fn new_threads_begin_as_the_default_profile_is_and_one_always_is() {
        let mut model = crate::testing::world();
        let mut send = |message| update(&mut model, 0, ModelMessage::Settings(message));
        send(Message::ProfileAdded);
        send(Message::ProfileAdded);
        let ids: Vec<_> = model.settings.profiles.iter().map(|of| of.id.0).collect();
        assert_eq!(ids, [0, 1, 2, 3]);

        let mut profile = model.settings.profiles[3].clone();
        profile.effort = Effort::High;
        for message in [
            Message::ProfileChanged(profile.clone()),
            Message::DefaultProfileChosen(profile.id),
        ] {
            update(&mut model, 0, ModelMessage::Settings(message));
        }
        model.start(0, WindowId::MAIN, None, None);
        let begun = select::current(&model, WindowId::MAIN).unwrap();
        assert_eq!(model.threads[&begun].desk.setup, Setup::of(&profile));

        for id in [3, 2, 1, 0] {
            let removed = Message::ProfileRemoved(ProfileId(id));
            update(&mut model, 0, ModelMessage::Settings(removed));
        }
        assert_eq!(model.settings.profiles.len(), 1);
        assert_eq!(model.settings.default_profile, ProfileId(0));
    }
}
