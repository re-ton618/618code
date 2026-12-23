//! What can be typed after a slash in a message box: the app's own commands,
//! which it carries out itself and at once, then what the agent knows in the
//! thread's folder, which goes to it as any message does ([`crate::omp`]
//! tells which of its own are left out, and why).
//!
//! What the agent knows is told by the process of any thread in the folder.
//! Where there was none yet it is asked for as the menu opens.

use std::collections::{BTreeMap, BTreeSet};

use nsh_core::prelude::SharedString;

use super::catalog;
use super::tabs::{Kind as Tab, Message as TabMessage};
use super::thread::{Desk, Draft, Thread};
use super::threads::{self, Message as ThreadMessage};
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach, Status, ThreadId};
use crate::agent::{Effort, Offered, Permission, Slash, Slashes};

/// Whose a command is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    App,
    Agent,
    Skill,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Command {
    /// Without the slash.
    pub(crate) name: SharedString,
    pub(crate) about: SharedString,
    /// What may follow it; empty for nothing that has to.
    pub(crate) takes: SharedString,
    pub(crate) kind: Kind,
}

impl Command {
    fn own(name: &'static str, about: &'static str, takes: &'static str) -> Self {
        Self {
            name: name.into(),
            about: about.into(),
            takes: takes.into(),
            kind: Kind::App,
        }
    }
}

/// What the app's own are called, and what else they are found under.
const NEW: &str = "new";
const CLEAR: &str = "clear";
const MODEL: [&str; 3] = ["model", "models", "switch"];
const EFFORT: &str = "effort";
const PERMISSION: &str = "permission";
const SKILL: [&str; 2] = ["skill", "skills"];
const ATTACH: &str = "attach";
const STOP: &str = "stop";
/// What the names of skills begin with.
const SKILLS: &str = "skill:";

/// What the agents know, by the folder they work in.
#[derive(Debug, Default)]
pub(crate) struct State {
    known: BTreeMap<ProjectId, Slashes>,
    /// Those that are being asked for.
    asked: BTreeSet<ProjectId>,
}

impl State {
    /// Takes what an agent told of a folder; whether that is any news.
    pub(in crate::model) fn know(&mut self, project: ProjectId, slashes: Slashes) -> bool {
        if self.known.get(&project) == Some(&slashes) {
            return false;
        }
        self.known.insert(project, slashes);
        true
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The menu opened for the thread: the list is to be there.
    Wanted(ThreadId),
    /// What an agent told of the folder; none where it could not.
    Told(ProjectId, Option<Slashes>),
    /// One of the app's own, by its name, and what was typed after it.
    Run(ThreadId, SharedString, SharedString),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Wanted(thread) => {
            let Some(project) = model.desk(thread).map(|desk| desk.project) else {
                return Reach::Nothing.into();
            };
            let commands = &mut model.commands;
            if commands.known.contains_key(&project) || !commands.asked.insert(project) {
                return Reach::Nothing.into();
            }
            Outcome {
                reach: Reach::Nothing,
                effects: vec![Effect::AskCommands(project)],
            }
        }
        Message::Told(project, slashes) => {
            model.commands.asked.remove(&project);
            let news = slashes.is_some_and(|slashes| model.commands.know(project, slashes));
            if news { Reach::Model } else { Reach::Nothing }.into()
        }
        Message::Run(thread, name, rest) => model.run(now, thread, &name, &rest).into(),
    }
}

impl Model {
    /// Carries out the app's own command `name`, with what was typed after
    /// it. It is no longer in the message box then.
    pub(super) fn run(&mut self, now: Millis, id: ThreadId, name: &str, rest: &str) -> Vec<Effect> {
        let Some(desk) = self.desk_mut(id) else {
            return Vec::new();
        };
        if desk.draft.text.trim_start().starts_with('/') {
            desk.draft.text.clear();
        }
        let selector = desk.setup.model.clone();
        let rest = rest.trim();
        let word = rest.to_lowercase();
        let choice = match name {
            NEW | CLEAR => return self.begin_another(now, id, rest),
            STOP => {
                let mut effects = self.stop(now, id);
                effects.push(Effect::SaveWork);
                return effects;
            }
            ATTACH => return vec![Effect::ChooseFiles(id), Effect::SaveWork],
            _ if SKILL.contains(&name) => return self.use_skill(now, id, rest),
            _ if MODEL.contains(&name) => {
                named(self, &selector, &word).map(|of| ThreadMessage::ModelChosen(id, of))
            }
            EFFORT => Effort::from_slug(&word)
                .filter(|effort| catalog::efforts(self, &selector).contains(effort))
                .map(|effort| ThreadMessage::EffortChosen(id, effort)),
            PERMISSION => Permission::from_slug(&word)
                .map(|permission| ThreadMessage::PermissionChosen(id, permission)),
            _ => return Vec::new(),
        };
        match choice {
            Some(choice) => threads::update(self, now, choice).effects,
            // What was meant is not clear: all of it is in that panel.
            None => vec![Effect::OpenSetup(id), Effect::SaveWork],
        }
    }

    /// Puts an empty thread like `id` in the place of its tab. That one
    /// stays in the sidebar and goes on with what it does. The new one is
    /// told `text`, if there is any, with the files that were to go along.
    fn begin_another(&mut self, now: Millis, id: ThreadId, text: &str) -> Vec<Effect> {
        let old = Tab::Thread(id);
        let (Some(window), Some(desk)) = (self.windows.window_of(old), self.desk_mut(id)) else {
            return Vec::new();
        };
        let draft = Draft {
            text: text.to_owned(),
            files: std::mem::take(&mut desk.draft.files),
        };
        let desk = Desk {
            draft: Draft::default(),
            setup: desk.setup.clone(),
            project: desk.project,
        };
        let another = self.add_thread(desk, now);
        let new = Tab::Thread(another);
        let mut effects = self.arrange(window, TabMessage::Replace { old, new });
        effects.push(Effect::FocusComposer(another));
        if text.is_empty() {
            if let Some(desk) = self.desk_mut(another) {
                desk.draft = draft;
            }
            effects.push(Effect::SaveWork);
        } else {
            effects.extend(self.send(now, another, draft));
        }
        effects
    }

    /// `/skill omarchy do it` is `/skill:omarchy do it`. Without the name of
    /// one, the message box is left at where theirs begin: the menu has them.
    fn use_skill(&mut self, now: Millis, id: ThreadId, rest: &str) -> Vec<Effect> {
        let text = format!("/{SKILLS}{rest}");
        let is_one = find(self, id, word(&text).0).is_some();
        let Some(desk) = self.desk_mut(id) else {
            return Vec::new();
        };
        if is_one {
            let files = std::mem::take(&mut desk.draft.files);
            return self.send(now, id, Draft { text, files });
        }
        let caret = text.encode_utf16().count() as u32;
        desk.draft.text = text;
        // As if it were typed there: that opens the menu.
        self.hints.typed();
        vec![
            Effect::FocusComposer(id),
            Effect::PlaceCaret(id, caret),
            Effect::SaveWork,
        ]
    }
}

/// The model that `words` clearly names: by its whole name, or as the only
/// one with all of them in it, of those of the provider in use or of all.
fn named(model: &Model, in_use: &str, words: &str) -> Option<SharedString> {
    if words.is_empty() {
        return None;
    }
    let provider = |selector: &str| selector.split('/').next().map(str::to_owned);
    let models = &model.offers.catalog.models;
    let is = |by: &dyn Fn(&str, &str) -> bool| {
        let fits = |of: &&Offered| by(&of.name.to_lowercase(), &of.selector.to_lowercase());
        let all: Vec<_> = models.iter().filter(fits).collect();
        let of_provider = |of: &&&Offered| provider(&of.selector) == provider(in_use);
        let mut near = all.iter().filter(of_provider);
        match (&all[..], near.next(), near.next()) {
            ([one], ..) => Some(one.selector.clone()),
            (_, Some(one), None) => Some(one.selector.clone()),
            _ => None,
        }
    };
    let whole = |name: &str, selector: &str| {
        name == words || selector == words || selector.rsplit('/').next() == Some(words)
    };
    let has_all = |name: &str, selector: &str| {
        let mut words = words.split_whitespace();
        words.all(|word| name.contains(word) || selector.contains(word))
    };
    is(&whole).or_else(|| is(&has_all))
}

/// The command `text` begins with, without its slash, and what follows it;
/// empty where it begins with none.
fn word(text: &str) -> (&str, &str) {
    let Some(text) = text.trim_start().strip_prefix('/') else {
        return ("", "");
    };
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

/// The thread, where what is typed in it may be a command: not for one that
/// works for another, nor where it is the answer to a question.
fn commanded(model: &Model, thread: ThreadId) -> Option<&Thread> {
    let of = model.threads.get(&thread)?;
    (of.parent.is_none() && of.status != Status::AwaitsAnswer).then_some(of)
}

/// The command of the app's own that is typed in the thread, and what
/// follows it.
pub(super) fn own(model: &Model, thread: ThreadId) -> Option<(String, String)> {
    let (name, rest) = word(&commanded(model, thread)?.desk.draft.text);
    is_own(name).then(|| (name.to_owned(), rest.to_owned()))
}

fn is_own(name: &str) -> bool {
    [NEW, CLEAR, EFFORT, PERMISSION, ATTACH, STOP].contains(&name)
        || MODEL.contains(&name)
        || SKILL.contains(&name)
}

/// Why what is typed cannot be sent.
pub(super) enum Refusal {
    /// It may still become the name of a skill.
    Unfinished,
    For(SharedString),
}

/// Whether what is typed in the thread is a command that cannot be sent. What
/// names none is a message.
pub(super) fn refusal(model: &Model, thread: ThreadId) -> Option<Refusal> {
    let text = commanded(model, thread)?.desk.draft.text.trim_start();
    let (name, _) = word(text);
    if name.is_empty() || is_own(name) {
        return None;
    }
    if name == SKILLS {
        return Some(Refusal::Unfinished);
    }
    let project = model.desk(thread)?.project;
    let known = model.commands.known.get(&project)?;
    if let Some((_, instead)) = known.refused.iter().find(|(of, _)| *of == *name) {
        let why = format!("/{name} is not used here. {instead}");
        return Some(Refusal::For(why.into()));
    }
    let skill = name.strip_prefix(SKILLS)?;
    let mut names = known.offered.iter().map(|of| of.name.as_str());
    if names.clone().any(|of| of == name) {
        None
    } else if text.ends_with(name) && names.any(|of| of.starts_with(name)) {
        Some(Refusal::Unfinished)
    } else {
        let why = format!("There is no skill called {skill}.");
        Some(Refusal::For(why.into()))
    }
}

/// What the agent knows as `name` in the thread's folder.
fn find<'a>(model: &'a Model, thread: ThreadId, name: &str) -> Option<&'a Slash> {
    let project = model.desk(thread)?.project;
    let known = model.commands.known.get(&project)?;
    known.offered.iter().find(|of| of.name == *name)
}

// Selects.

/// Those that can be used in the thread: the app's first, then the agent's,
/// then skills.
pub(crate) fn of(model: &Model, thread: ThreadId) -> Vec<Command> {
    let Some(of) = commanded(model, thread) else {
        return Vec::new();
    };
    let about = "Begin another like this one in its place";
    let mut all = vec![Command::own(NEW, about, "")];
    // The same by its other name, for who looks for that.
    let (typed, _) = word(&of.desk.draft.text);
    if !typed.is_empty() && CLEAR.starts_with(typed) {
        all.push(Command::own(CLEAR, about, ""));
    }
    all.extend([
        Command::own(MODEL[0], "Choose the model", ""),
        Command::own(EFFORT, "Set how long the model thinks", "how long"),
        Command::own(
            PERMISSION,
            "Set what it may do without asking",
            "what it may do",
        ),
    ]);
    let known = model.commands.known.get(&of.desk.project);
    let offered = known.map_or(&[][..], |known| &known.offered);
    if offered.iter().any(|of| of.skill) {
        all.push(Command::own(SKILL[0], "See the skills", ""));
    }
    all.push(Command::own(ATTACH, "Attach files", ""));
    if of.status.in_turn() {
        all.push(Command::own(STOP, "Stop the turn", ""));
    }
    let of_agent = |skill: bool| {
        let offered = offered.iter();
        offered.filter(move |of| of.skill == skill && !is_own(&of.name))
    };
    all.extend(of_agent(false).chain(of_agent(true)).map(|of| Command {
        name: of.name.clone(),
        about: of.about.clone(),
        takes: of.takes.clone(),
        kind: if of.skill { Kind::Skill } else { Kind::Agent },
    }));
    all
}

/// What may follow the command `name`, as whole words; empty where anything
/// may. The one in use says so.
pub(crate) fn choices(model: &Model, thread: ThreadId, name: &str) -> Vec<Command> {
    let Some(setup) = commanded(model, thread).map(|of| &of.desk.setup) else {
        return Vec::new();
    };
    let choice = |slug, label: &'static str, chosen| {
        let about = if chosen {
            format!("{label}, in use").into()
        } else {
            label.into()
        };
        Command {
            name: SharedString::from(slug),
            about,
            takes: SharedString::default(),
            kind: Kind::App,
        }
    };
    match name {
        EFFORT => catalog::efforts(model, &setup.model)
            .into_iter()
            .map(|of| choice(of.slug(), of.label(), setup.effort == of))
            .collect(),
        PERMISSION => Permission::ALL
            .map(|of| choice(of.slug(), of.label(), setup.permission == of))
            .into(),
        _ => Vec::new(),
    }
}

/// Why the command that is typed in the thread cannot be sent, where there is
/// something to say of that.
pub(crate) fn refused(model: &Model, thread: ThreadId) -> Option<SharedString> {
    match refusal(model, thread)? {
        Refusal::Unfinished => None,
        Refusal::For(why) => Some(why),
    }
}
