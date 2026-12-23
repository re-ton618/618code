//! What the user set. The theme, the layout's choices and the keys are kept
//! for the next run ([`crate::storage`]); the profiles and the simulation
//! are this run's.

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::keybinds::{self, Keybinds};
use super::tabs::{Kind, Message as TabMessage};
use super::{Effect, Millis, Model, Outcome, Reach, WindowId, chat};
use crate::agent::{Effort, Permission, Provider};
use crate::simulator::Control;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ProfileId(pub(crate) u32);

/// An agent, and how a thread with it begins.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    pub(crate) id: ProfileId,
    pub(crate) name: SharedString,
    /// The program that runs it.
    pub(crate) agent: Agent,
    pub(crate) provider: Provider,
    /// The models it offers.
    pub(crate) models: Vec<SharedString>,
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
    /// The tokens a conversation with it may take.
    pub(crate) context: u32,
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

/// How fast the simulated agents work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Speed {
    Half,
    #[default]
    Normal,
    Double,
    Fast,
}

impl Speed {
    pub(crate) const ALL: [Self; 4] = [Self::Half, Self::Normal, Self::Double, Self::Fast];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Half => "0.5\u{d7}",
            Self::Normal => "1\u{d7}",
            Self::Double => "2\u{d7}",
            Self::Fast => "5\u{d7}",
        }
    }

    pub(crate) const fn factor(self) -> f64 {
        match self {
            Self::Half => 0.5,
            Self::Normal => 1.0,
            Self::Double => 2.0,
            Self::Fast => 5.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub(crate) theme: theme::Id,
    pub(crate) composer: WhileWorking,
    pub(crate) tools: ToolDensity,
    pub(crate) keybinds: Keybinds,
    pub(crate) profiles: Vec<Profile>,
    /// The profile a thread begins with unless another is picked.
    pub(crate) default_profile: ProfileId,
    pub(crate) speed: Speed,
    /// Every thread streams, without end.
    pub(crate) stress: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: theme::Id::default(),
            composer: WhileWorking::default(),
            tools: ToolDensity::default(),
            keybinds: Keybinds::default(),
            profiles: profiles(),
            default_profile: ProfileId(0),
            speed: Speed::default(),
            stress: false,
        }
    }
}

/// A program that runs threads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Agent {
    pub(crate) name: &'static str,
    /// Whose models it runs, the ones it begins with first.
    pub(crate) providers: &'static [Provider],
}

const OMP: Agent = Agent {
    name: "OMP",
    providers: &[Provider::Anthropic, Provider::Google, Provider::OpenAi],
};
const ANTIGRAVITY: Agent = Agent {
    name: "Antigravity",
    providers: &[Provider::Google],
};
const PI: Agent = Agent {
    name: "Pi",
    providers: &[Provider::OpenAi, Provider::Anthropic, Provider::Google],
};
const CLAUDE_CODE: Agent = Agent {
    name: "Claude Code",
    providers: &[Provider::Anthropic],
};

impl Agent {
    pub(crate) const ALL: [Self; 4] = [OMP, ANTIGRAVITY, PI, CLAUDE_CODE];
}

/// The models of a provider, and the tokens a conversation with one may
/// take.
const fn offered(provider: Provider) -> (&'static [&'static str], u32) {
    match provider {
        Provider::Anthropic => (&["Opus", "Sonnet", "Haiku"], 200_000),
        Provider::Google => (&["Gemini Pro", "Gemini Flash"], 1_000_000),
        Provider::OpenAi => (&["GPT", "GPT mini"], 400_000),
    }
}

impl Profile {
    fn new(id: u32, name: &'static str, agent: Agent) -> Self {
        let mut profile = Self {
            id: ProfileId(id),
            name: name.into(),
            agent,
            provider: agent.providers[0],
            models: Vec::new(),
            model: SharedString::default(),
            effort: Effort::default(),
            permission: Permission::default(),
            context: 0,
        };
        profile.runs(agent.providers[0]);
        profile
    }

    /// It is to be run by `agent`, with the models it has where that agent
    /// runs them too.
    pub(crate) fn run_by(&mut self, agent: Agent) {
        self.agent = agent;
        if !agent.providers.contains(&self.provider) {
            self.runs(agent.providers[0]);
        }
    }

    /// It is to run the models of `provider`.
    pub(crate) fn runs(&mut self, provider: Provider) {
        let (models, context) = offered(provider);
        self.provider = provider;
        self.models = models.iter().map(|&model| model.into()).collect();
        self.model = models[0].into();
        self.context = context;
    }
}

/// The four profiles the app begins with.
fn profiles() -> Vec<Profile> {
    vec![
        Profile::new(0, "Claude", OMP),
        Profile::new(1, "Google", ANTIGRAVITY),
        Profile::new(2, "OpenAI", PI),
        Profile::new(3, "Claude Code", CLAUDE_CODE),
    ]
}

impl Settings {
    pub(crate) fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub(crate) fn default_profile(&self) -> &Profile {
        self.profile(self.default_profile)
            .unwrap_or(&self.profiles[0])
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    ThemeChosen(theme::Id),
    ComposerChosen(WhileWorking),
    ToolsChosen(ToolDensity),
    Keybinds(keybinds::Change),
    /// The profile of this id is to be as given.
    ProfileChanged(Profile),
    DefaultProfileChosen(ProfileId),
    SpeedChosen(Speed),
    /// Every thread is to stream, or no longer to begin again.
    StressChosen(bool),
    /// The threads are to be those the app begins with.
    DemoReset,
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let settings = &mut model.settings;
    let effects = match message {
        Message::ThemeChosen(id) if id == settings.theme => return Reach::Nothing.into(),
        Message::ThemeChosen(id) => {
            settings.theme = id;
            vec![Effect::ApplyTheme(id), Effect::SaveSettings]
        }
        Message::ComposerChosen(composer) => {
            settings.composer = composer;
            vec![Effect::SaveSettings]
        }
        Message::ToolsChosen(density) => {
            settings.tools = density;
            vec![Effect::SaveSettings]
        }
        Message::Keybinds(change) => {
            settings.keybinds.update(change);
            vec![Effect::SaveSettings]
        }
        Message::ProfileChanged(profile) => {
            let Some(kept) = settings.profiles.iter_mut().find(|of| of.id == profile.id) else {
                return Reach::Nothing.into();
            };
            *kept = profile;
            Vec::new()
        }
        Message::DefaultProfileChosen(id) => {
            if settings.profile(id).is_some() {
                settings.default_profile = id;
            }
            Vec::new()
        }
        Message::SpeedChosen(speed) => {
            settings.speed = speed;
            vec![Effect::Simulate(Control::Speed(speed.factor()))]
        }
        Message::StressChosen(on) if on == settings.stress => return Reach::Nothing.into(),
        Message::StressChosen(on) => {
            settings.stress = on;
            let mut effects = vec![Effect::Simulate(Control::Stress(on))];
            if on {
                effects.extend(model.stream_everywhere(now));
            }
            effects
        }
        Message::DemoReset => model.reset(now),
    };
    effects.into()
}

impl Model {
    /// The world the app begins with again, in the windows there are and
    /// with the settings as they are. The tabs of threads begun since go.
    fn reset(&mut self, now: Millis) -> Vec<Effect> {
        self.settings.stress = false;
        let fresh = Self::new(now, self.settings.clone(), None);
        self.threads = fresh.threads;
        self.recent = fresh.recent;
        self.usage = fresh.usage;
        self.chat = chat::State::default();
        self.resets += 1;
        let mut effects = vec![
            Effect::Simulate(Control::Stress(false)),
            Effect::Simulate(Control::Reset),
        ];
        let gone: Vec<(WindowId, Kind)> = self
            .windows
            .iter()
            .flat_map(|window| {
                window
                    .tabs
                    .kinds()
                    .into_iter()
                    .map(|kind| (window.id, kind))
            })
            .filter(|(_, kind)| {
                kind.thread()
                    .is_some_and(|thread| !self.threads.contains_key(&thread))
            })
            .collect();
        for (window, kind) in gone {
            effects.extend(self.arrange(window, TabMessage::Close(kind)));
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::thread::Setup;
    use crate::model::{Message as ModelMessage, select, update};

    #[test]
    fn a_profile_takes_models_its_new_agent_runs_and_new_threads_follow() {
        let mut model = Model::new(0, Settings::default(), None);
        let mut profile = model.settings.default_profile().clone();
        profile.runs(Provider::OpenAi);
        // Both run OpenAI's: nothing else changes.
        profile.run_by(PI);
        assert_eq!(profile.model.as_str(), "GPT");
        profile.run_by(CLAUDE_CODE);
        assert_eq!(profile.provider, Provider::Anthropic);
        assert!(profile.models.contains(&profile.model));

        profile.effort = Effort::High;
        let changed = Message::ProfileChanged(profile.clone());
        update(&mut model, 0, ModelMessage::Settings(changed));
        model.start(0, WindowId::MAIN, None, None);
        let begun = select::current(&model, WindowId::MAIN).unwrap();
        assert_eq!(model.threads[&begun].desk.setup, Setup::of(&profile));
    }
}
