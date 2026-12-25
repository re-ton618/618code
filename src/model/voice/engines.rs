//! What turns speech into text: the engines OMP has on this computer or
//! reaches at a provider, which of them is used, and what each still needs,
//! a download or a key.
//!
//! A key passes through here on its way to OMP, which keeps it, and stays in
//! no state: only whether one is being kept, or why it was not.

use std::fmt;

use nsh_core::prelude::SharedString;

use crate::model::catalog::Asked;
use crate::model::settings::Server;
use crate::model::{Effect, Model, Outcome, Reach};

/// The one for who chose none: the most accurate of those that hear several
/// languages, and nothing leaves the computer.
const SUGGESTED: &str = "local/fluid-speech-pro";
/// What OMP calls the engines on this computer. A provider's are called by
/// its own name, and those of a server by [`Server::provider`].
pub(crate) const LOCAL: &str = "local";
/// The providers whose key brings engines, as OMP calls them and as they
/// are written.
pub(crate) const KEYED: [(&str, &str); 2] = [("openai", "OpenAI"), ("openrouter", "OpenRouter")];
/// Where the user's own server is said to be.
pub(crate) const YOUR_SERVER: &str = "Your server";

/// Where an engine does its work, and so where the sound goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Here,
    /// At this provider.
    Cloud(SharedString),
}

/// Whether an engine can be used.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ready {
    Yes,
    /// It is to be downloaded, about this many MB; 0 where that is not
    /// known.
    Missing(u32),
    /// How much of it is there, where that is known.
    Downloading(Option<f32>),
    NeedsKey,
    Failed(SharedString),
}

/// How an engine comes to know the language that is spoken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hears {
    /// It knows no other than English.
    English,
    /// It finds out by itself, and cannot be told.
    Itself,
    /// It is told, or finds out.
    Told,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Engine {
    pub(crate) selector: SharedString,
    pub(crate) name: SharedString,
    /// What it is good at; empty where that is not known.
    pub(crate) about: SharedString,
    pub(crate) place: Place,
    pub(crate) hears: Hears,
    pub(crate) ready: Ready,
}

/// A microphone of the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Microphone {
    /// The system's name of it.
    pub(crate) id: SharedString,
    pub(crate) name: SharedString,
}

/// A key, which is told to OMP and never shown, logged or saved.
#[derive(Clone, PartialEq)]
pub(crate) struct Secret(String);

impl Secret {
    /// What was typed or pasted, if it can be a key.
    pub(crate) fn new(typed: &str) -> Option<Self> {
        let key = typed.trim();
        let whole = !key.is_empty() && !key.contains(char::is_whitespace);
        whole.then(|| Self(key.to_owned()))
    }

    /// Anything that is not to be told, though it is no key.
    pub(crate) fn any(typed: &str) -> Self {
        Self(typed.to_owned())
    }

    /// In place of a key that is to be gone: OMP can be given another, not
    /// none.
    fn none() -> Self {
        Self("none".to_owned())
    }

    /// For OMP, and nobody else.
    pub(crate) fn tell(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// What a key is kept for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Keeping {
    /// The provider of this name.
    Provider(SharedString),
    /// The server of one's own, which is to be this one as soon as its key
    /// is kept.
    Server(Server),
    /// The server that was used before, whose key is not to stay with OMP.
    Former(Server),
}

impl Keeping {
    /// Whose key it is, as OMP calls it.
    pub(crate) fn of(&self) -> String {
        match self {
            Self::Provider(provider) => provider.to_string(),
            Self::Server(server) | Self::Former(server) => server.provider(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// How far it is with asking for the engines.
    pub(crate) asked: Asked,
    /// Those OMP told of.
    told: Vec<Engine>,
    /// Those it does not tell of: the user's own server's, and the chosen
    /// one where it is gone from the list.
    besides: Vec<Engine>,
    /// Those that can be recorded from, but for the system's default.
    pub(crate) microphones: Vec<Microphone>,
    /// The one that downloads; others wait for it.
    download: Option<Download>,
    /// What a key is being kept for: one at a time, and nothing else is given
    /// to OMP until that is done.
    pub(crate) keeping: Option<Keeping>,
    /// The last key that was not kept, and why.
    pub(crate) refused: Option<(Keeping, SharedString)>,
}

#[derive(Debug, PartialEq)]
struct Download {
    selector: SharedString,
    /// It is to end, and its end is not told yet.
    cancelled: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The list is to be there: the app starts, or the page opens.
    Wanted,
    Told(Result<Vec<Engine>, SharedString>),
    MicrophonesTold(Vec<Microphone>),
    /// Choose it, and download it where it is missing.
    Take(SharedString),
    /// Its download is to end.
    Cancel(SharedString),
    /// This many percent of it are there.
    Loaded(SharedString, u8),
    /// Its download ended, or did not come to one.
    Ended(SharedString, Result<(), SharedString>),
    /// A key was given for the provider.
    KeyGiven(SharedString, Secret),
    /// A server of one's own is to be used, with a key where one was typed.
    ServerGiven {
        address: SharedString,
        model: SharedString,
        key: Option<Secret>,
    },
    ServerRemoved,
    Kept(Keeping, Result<(), SharedString>),
}

/// What the store is asked to do, all of it through OMP but the microphones.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Task {
    List,
    ListMicrophones,
    Download(SharedString),
    EndDownload,
    Keep(Keeping, Secret),
}

impl From<Task> for Effect {
    fn from(task: Task) -> Self {
        Self::VoiceEngines(task)
    }
}

pub(crate) fn update(model: &mut Model, message: Message) -> Outcome {
    let effects = match message {
        Message::Wanted => {
            let tasks = [Task::List, Task::ListMicrophones].map(Effect::from);
            return Outcome {
                reach: Reach::Nothing,
                effects: tasks.into(),
            };
        }
        Message::Told(Ok(engines)) => model.engines_told(engines),
        // What is known already is still so.
        Message::Told(Err(_)) if model.voice.engines.asked == Asked::Told => {
            return Reach::Nothing.into();
        }
        Message::Told(Err(why)) => {
            model.voice.engines.asked = Asked::Failed(why);
            model.find_besides();
            Vec::new()
        }
        Message::MicrophonesTold(microphones) => {
            if model.voice.engines.microphones == microphones {
                return Reach::Nothing.into();
            }
            model.voice.engines.microphones = microphones;
            Vec::new()
        }
        Message::Take(selector) => model.take_engine(selector),
        Message::Cancel(selector) => model.cancel_download(&selector),
        Message::Loaded(selector, percent) => {
            let share = Ready::Downloading(Some(f32::from(percent) / 100.0));
            let engine = model.voice.engines.told(&selector);
            match engine.filter(|of| matches!(of.ready, Ready::Downloading(_))) {
                Some(engine) if engine.ready != share => engine.ready = share,
                _ => return Reach::Nothing.into(),
            }
            Vec::new()
        }
        Message::Ended(selector, how) => model.download_ended(&selector, how),
        // What came first is not to end over what came after it.
        Message::KeyGiven(..) | Message::ServerGiven { .. } | Message::ServerRemoved
            if model.voice.engines.keeping.is_some() =>
        {
            return Reach::Nothing.into();
        }
        Message::KeyGiven(provider, key) => model.keep(Keeping::Provider(provider), key),
        Message::ServerGiven {
            address,
            model: name,
            key,
        } => model.server_given(&address, &name, key),
        Message::ServerRemoved => model.serve(None),
        Message::Kept(keeping, outcome) => model.kept(keeping, outcome),
    };
    effects.into()
}

impl State {
    fn told(&mut self, selector: &str) -> Option<&mut Engine> {
        self.told.iter_mut().find(|of| of.selector == *selector)
    }

    /// Begins the download of one that waits for it, unless one is not over.
    fn next_download(&mut self) -> Vec<Effect> {
        let waits = |of: &&Engine| matches!(of.ready, Ready::Downloading(_));
        if self.download.is_some() {
            return Vec::new();
        }
        let Some(next) = self.told.iter().find(waits) else {
            return Vec::new();
        };
        let selector = next.selector.clone();
        self.download = Some(Download {
            selector: selector.clone(),
            cancelled: false,
        });
        vec![Task::Download(selector).into()]
    }
}

impl Model {
    fn engines_told(&mut self, mut engines: Vec<Engine>) -> Vec<Effect> {
        let state = &mut self.voice.engines;
        for engine in &mut engines {
            // The disk does not tell of a download that goes on, nor why one
            // failed.
            let known = state.told(&engine.selector).map(|of| &of.ready);
            if let (Ready::Missing(_), Some(Ready::Downloading(_) | Ready::Failed(_))) =
                (&engine.ready, known)
            {
                engine.ready = known.cloned().unwrap_or(Ready::Yes);
            }
        }
        state.told = engines;
        state.asked = Asked::Told;
        self.find_besides();
        Vec::new()
    }

    /// Finds the engines OMP does not tell of.
    fn find_besides(&mut self) {
        let voice = &self.settings.voice;
        let mut besides: Vec<Engine> = voice.server.iter().map(of_server).collect();
        let state = &mut self.voice.engines;
        let known = |selector: &SharedString| {
            let mut all = state.told.iter().chain(&besides);
            all.any(|of| of.selector == *selector)
        };
        if state.asked == Asked::Told && !voice.engine.is_empty() && !known(&voice.engine) {
            let cloud = |of: &Engine| of.place != Place::Here;
            let provider = voice.engine.split('/').next().unwrap_or_default();
            let of_provider = |of: &&Engine| of.selector.split('/').next() == Some(provider);
            let has_key = state.told.iter().filter(of_provider).any(cloud);
            besides.push(lost(&voice.engine, has_key));
        }
        state.besides = besides;
    }

    fn choose_engine(&mut self, selector: SharedString) -> Vec<Effect> {
        self.settings.voice.engine = selector;
        self.find_besides();
        vec![Effect::SaveSettings]
    }

    fn take_engine(&mut self, selector: SharedString) -> Vec<Effect> {
        let mut effects = self.choose_engine(selector.clone());
        let state = &mut self.voice.engines;
        let engine = state.told(&selector);
        if let Some(engine) = engine
            && matches!(engine.ready, Ready::Missing(_) | Ready::Failed(_))
        {
            engine.ready = Ready::Downloading(None);
            effects.extend(state.next_download());
        }
        effects
    }

    fn cancel_download(&mut self, selector: &str) -> Vec<Effect> {
        let state = &mut self.voice.engines;
        let Some(engine) = state.told(selector) else {
            return Vec::new();
        };
        engine.ready = Ready::Missing(0);
        // How large it is, is told with the list.
        let mut effects = vec![Task::List.into()];
        if let Some(download) = state.download.as_mut()
            && download.selector == *selector
            && !download.cancelled
        {
            download.cancelled = true;
            effects.push(Task::EndDownload.into());
        }
        effects
    }

    fn download_ended(&mut self, selector: &str, how: Result<(), SharedString>) -> Vec<Effect> {
        let state = &mut self.voice.engines;
        let ended = state.download.take_if(|of| of.selector == *selector);
        if let Some(Download {
            cancelled: false, ..
        }) = ended
            && let Some(engine) = state.told(selector)
        {
            engine.ready = match how {
                Ok(()) => Ready::Yes,
                Err(why) => Ready::Failed(why),
            };
        }
        // What the disk was said to have may be from before the end.
        let mut effects = vec![Task::List.into()];
        effects.extend(state.next_download());
        effects
    }

    fn keep(&mut self, keeping: Keeping, key: Secret) -> Vec<Effect> {
        let state = &mut self.voice.engines;
        state.refused = None;
        state.keeping = Some(keeping.clone());
        vec![Task::Keep(keeping, key).into()]
    }

    fn kept(&mut self, keeping: Keeping, outcome: Result<(), SharedString>) -> Vec<Effect> {
        self.voice.engines.keeping = None;
        match (outcome, keeping) {
            (Err(_), Keeping::Former(server)) => {
                let why = format!("OMP still has the key of {}.", server.address);
                self.voice.engines.refused = Some((Keeping::Former(server), why.into()));
                Vec::new()
            }
            (Err(why), keeping) => {
                self.voice.engines.refused = Some((keeping, why));
                Vec::new()
            }
            // Its engines are there now.
            (Ok(()), Keeping::Provider(_)) => vec![Task::List.into()],
            (Ok(()), Keeping::Server(server)) => self.serve(Some(server)),
            (Ok(()), Keeping::Former(_)) => Vec::new(),
        }
    }

    fn server_given(&mut self, address: &str, name: &str, key: Option<Secret>) -> Vec<Effect> {
        let last = self.settings.voice.server.as_ref();
        let had_key = last.is_some_and(|of| of.keyed);
        let same = last.is_some_and(|of| of.address == *address);
        let server = Server {
            address: address.to_owned().into(),
            model: name.to_owned().into(),
            keyed: key.is_some() || (had_key && same),
        };
        match key {
            Some(key) => self.keep(Keeping::Server(server), key),
            None => self.serve(Some(server)),
        }
    }

    /// The server of one's own is this one, which is then the one used. What
    /// OMP has of the key of another is overwritten.
    fn serve(&mut self, server: Option<Server>) -> Vec<Effect> {
        let last = self.settings.voice.server.take();
        let was_used =
            last.as_ref().map(Server::selector) == Some(self.settings.voice.engine.clone());
        let next = server.as_ref().map(Server::provider);
        let former = last.filter(|last| last.keyed && Some(last.provider()) != next);
        let chosen = match &server {
            Some(server) => server.selector(),
            None if was_used => SharedString::default(),
            None => self.settings.voice.engine.clone(),
        };
        self.settings.voice.server = server;
        self.voice.engines.refused = None;
        let mut effects = self.choose_engine(chosen);
        if let Some(former) = former {
            effects.extend(self.keep(Keeping::Former(former), Secret::none()));
        }
        effects
    }
}

impl Server {
    /// What OMP calls it, and keeps its key under. Every address has a name
    /// of its own, so no server gets the key of another, whatever the app
    /// or OMP forgot. The name is to be the same in every version of the app.
    pub(crate) fn provider(&self) -> String {
        // FNV-1a.
        let hash = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        let hash = self.address.bytes().fold(0xcbf2_9ce4_8422_2325, hash);
        format!("618code-speech-{hash:016x}")
    }

    pub(crate) fn selector(&self) -> SharedString {
        format!("{}/{}", self.provider(), self.model).into()
    }
}

/// The name of a model, as OMP can be told it. OMP takes what is chosen for
/// a list, a pattern or a name with a wish behind it, and would go on to
/// another model than the one meant, at a provider perhaps: what has a
/// meaning there is not taken.
pub(crate) fn model_name(typed: &str) -> Option<SharedString> {
    let name = typed.trim();
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.+/:".contains(letter);
    let effort = name.rsplit_once(':').map(|(_, last)| last.to_lowercase());
    let wish = effort.is_some_and(|last| WISHES.contains(&last.as_str()));
    (!name.is_empty() && name.chars().all(plain) && !wish).then(|| name.to_owned().into())
}

/// How long a model is to think, as OMP takes it after a colon.
const WISHES: [&str; 11] = [
    "off",
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "persistent",
    "auto",
    "inherit",
];

/// The address of a server as OMP is told it: the part before the
/// protocol's own paths. None where it cannot be one, or has a password in
/// it, which would be kept in the open.
pub(crate) fn address(typed: &str) -> Option<SharedString> {
    let typed = typed.trim().trim_end_matches('/');
    let typed = typed.strip_suffix("/audio/transcriptions").unwrap_or(typed);
    let rest = ["http://", "https://"]
        .iter()
        .find_map(|scheme| typed.strip_prefix(scheme))?;
    let host = rest.split('/').next().unwrap_or_default();
    let odd = |letter: char| letter.is_whitespace() || letter == '?' || letter == '#';
    let whole = !host.is_empty() && !host.contains('@') && !rest.contains(odd);
    whole.then(|| typed.to_owned().into())
}

fn of_server(server: &Server) -> Engine {
    Engine {
        selector: server.selector(),
        name: server.model.clone(),
        about: server.address.clone(),
        place: Place::Cloud(YOUR_SERVER.into()),
        hears: Hears::Told,
        ready: Ready::Yes,
    }
}

/// The chosen one, which OMP does not tell of any more, though it has a key
/// of its provider or not.
fn lost(selector: &SharedString, has_key: bool) -> Engine {
    let (provider, id) = selector.split_once('/').unwrap_or(("", selector));
    let keyed = KEYED.iter().find(|(of, _)| *of == provider);
    let place = match keyed {
        Some((_, name)) => Place::Cloud((*name).into()),
        None if provider == LOCAL => Place::Here,
        None => Place::Cloud(provider.to_owned().into()),
    };
    let ready = if keyed.is_some() && !has_key {
        Ready::NeedsKey
    } else {
        Ready::Failed("OMP does not have it any more.".into())
    };
    Engine {
        selector: selector.clone(),
        name: id.to_owned().into(),
        about: SharedString::default(),
        place,
        hears: Hears::Told,
        ready,
    }
}

// Selects.

/// All there are.
pub(crate) fn all(model: &Model) -> impl Iterator<Item = &Engine> {
    let state = &model.voice.engines;
    state.told.iter().chain(&state.besides)
}

pub(crate) fn engine<'a>(model: &'a Model, selector: &str) -> Option<&'a Engine> {
    all(model).find(|of| of.selector == *selector)
}

/// The chosen one.
pub(crate) fn in_use(model: &Model) -> Option<&Engine> {
    engine(model, &model.settings.voice.engine)
}

/// The one for someone who chose none.
pub(crate) fn suggested(model: &Model) -> Option<&Engine> {
    engine(model, SUGGESTED).or_else(|| all(model).find(|of| of.place == Place::Here))
}

/// The providers there are engines of, but for the user's own server; those
/// a key is asked for come first and are always there.
pub(crate) fn providers(model: &Model) -> Vec<SharedString> {
    let mut providers: Vec<SharedString> = KEYED.map(|(_, name)| name.into()).into();
    for engine in all(model) {
        if let Place::Cloud(name) = &engine.place
            && *name != *YOUR_SERVER
            && !providers.contains(name)
        {
            providers.push(name.clone());
        }
    }
    providers
}

/// Whether OMP has a key of the provider: it tells of its engines then.
pub(crate) fn has_key(model: &Model, provider: &str) -> bool {
    let mut told = model.voice.engines.told.iter();
    told.any(|of| matches!(&of.place, Place::Cloud(name) if name == provider))
}

/// Whether OMP tells of it, so that it can be taken.
pub(crate) fn is_offered(model: &Model, selector: &str) -> bool {
    let own = model.settings.voice.server.as_ref();
    let mut told = model.voice.engines.told.iter();
    told.any(|of| of.selector == *selector) || own.is_some_and(|of| of.selector() == *selector)
}

/// Whether it is this one's turn to download, and not another's before it.
pub(crate) fn downloads_now(model: &Model, selector: &str) -> bool {
    let download = model.voice.engines.download.as_ref();
    download.is_some_and(|of| of.selector == *selector && !of.cancelled)
}

/// Makes one engine the chosen one, that `ready`.
#[cfg(test)]
pub(crate) fn stand_in(model: &mut Model, ready: Ready) {
    let engine = Engine {
        selector: "local/whisper-base".into(),
        name: "Whisper Base".into(),
        about: "The smallest.".into(),
        place: Place::Here,
        hears: Hears::Told,
        ready,
    };
    model.settings.voice.engine = engine.selector.clone();
    model.voice.engines.told = vec![engine];
    model.voice.engines.asked = Asked::Told;
    model.voice.engines.besides.clear();
}

#[cfg(test)]
mod tests;
