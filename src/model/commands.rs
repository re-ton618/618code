//! What can be typed after a slash in a message box: the app's own commands,
//! which it carries out itself and at once, then what the agent knows in the
//! thread's folder, which goes to it as any message does (each agent's module
//! tells which of its own are left out, and why).
//!
//! What the agent knows is told by the process of any thread in the folder.
//! Where there was none yet it is asked for as the menu opens, but where one
//! begins for what is typed just then.

use std::collections::{BTreeMap, BTreeSet};

use nsh_core::prelude::SharedString;

use super::aim::{Aim, Aimed};
use super::catalog;
use super::field::{self, Written};
use super::side_questions;
use super::steering::Way;
use super::tabs::{Kind as Tab, Message as TabMessage};
use super::thread::{Desk, Draft, Thread};
use super::threads::{self, Message as ThreadMessage};
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach, ThreadId};
use crate::agent::{
    Ability, Agent, Brought, Effort, Offered, Permission, SKILLS, Slash, Slashes, command_in,
};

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

/// What a command leaves to be chosen in the setup that it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Model,
    Effort,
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
/// Leads to what is asked of the folder: it is there only then.
const CODE: &str = "code";
/// OMP's word for it.
const ASIDE: &str = "btw";
/// The most words after one that names nothing which are still taken for a
/// slip, and not for a message that begins like a command.
const FEW: usize = 3;

/// What the agents know, by the folder they work in.
#[derive(Debug, Default)]
pub(crate) struct State {
    known: BTreeMap<(ProjectId, Agent), Slashes>,
    /// Those that are being asked for.
    asked: BTreeSet<(ProjectId, Agent)>,
    /// What the user has to answer before they can be known.
    held: BTreeMap<(ProjectId, Agent), Brought>,
}

impl State {
    /// Takes what an agent told of a folder; whether that is any news.
    pub(in crate::model) fn know(
        &mut self,
        project: ProjectId,
        agent: Agent,
        slashes: Slashes,
    ) -> bool {
        let of = (project, agent);
        self.held.remove(&of);
        self.asked.remove(&of);
        if self.known.get(&of) == Some(&slashes) {
            return false;
        }
        self.known.insert(of, slashes);
        true
    }

    /// Whether it is not known yet, and will be told.
    pub(in crate::model) fn is_asked(&self, of: (ProjectId, Agent)) -> bool {
        self.asked.contains(&of) && !self.known.contains_key(&of)
    }

    /// What the agent knows is to be asked for anew, in every folder.
    pub(in crate::model) fn forget(&mut self, agent: Agent) {
        self.known.retain(|(_, of), _| *of != agent);
    }

    /// The same in this folder, of every agent.
    pub(in crate::model) fn forget_in(&mut self, project: ProjectId) {
        self.known.retain(|(of, _), _| *of != project);
        self.held.retain(|(of, _), _| *of != project);
    }

    /// What is asked of the thread's folder first.
    fn held_in(&self, thread: &Desk) -> Option<&Brought> {
        self.held.get(&(thread.project, thread.setup.agent))
    }

    /// What the agent of the thread knows in its folder.
    fn known_in(&self, thread: &Desk) -> Option<&Slashes> {
        self.known.get(&(thread.project, thread.setup.agent))
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The menu opened for the thread: the list is to be there.
    Wanted(ThreadId),
    /// What an agent told of the folder or, where it could not, what the user
    /// has to answer first.
    Told(ProjectId, Agent, Result<Slashes, Option<Brought>>),
    /// One of the app's own, by its name, and what was typed after it.
    Run(ThreadId, SharedString, SharedString),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Wanted(thread) => {
            // A phone was told, or will be.
            let of = model.desk(thread).filter(|_| model.computer.is_none());
            let Some(of) = of.map(|of| (of.project, of.setup.agent)) else {
                return Reach::Nothing.into();
            };
            let (project, agent) = of;
            let begins = model.threads.get(&thread).is_some_and(|of| of.begins);
            let commands = &mut model.commands;
            if !agent.can(Ability::Commands)
                || commands.known.contains_key(&of)
                || !commands.asked.insert(of)
            {
                return Reach::Nothing.into();
            }
            let asks = (!begins).then_some(Effect::AskCommands(project, agent));
            Outcome {
                reach: Reach::Nothing,
                effects: asks.into_iter().collect(),
            }
        }
        Message::Told(project, agent, slashes) => {
            let commands = &mut model.commands;
            let of = (project, agent);
            commands.asked.remove(&of);
            let is_known = slashes.is_ok();
            let news = match slashes {
                Ok(slashes) => commands.know(project, agent, slashes),
                Err(Some(asked)) => commands.held.insert(of, asked.clone()) != Some(asked),
                Err(None) => false,
            };
            Outcome {
                reach: if news { Reach::Model } else { Reach::Nothing },
                effects: match is_known {
                    true => model.enter_again(now, project, agent),
                    // What was typed stays, for the user to say it once more.
                    false => Vec::new(),
                },
            }
        }
        Message::Run(thread, name, rest) => model.run(now, thread, &name, &rest).into(),
    }
}

impl Model {
    /// Carries out the app's own command `name`, with what was typed after
    /// it. Words that name nothing go back to the message box.
    pub(super) fn run(&mut self, now: Millis, id: ThreadId, name: &str, rest: &str) -> Vec<Effect> {
        let rest = rest.trim();
        match name {
            NEW | CLEAR => return self.begin_another(now, id, rest),
            STOP => {
                let mut effects = threads::update(self, now, ThreadMessage::Stopped(id)).effects;
                effects.push(Effect::SaveWork);
                return effects;
            }
            CODE => {
                let asked = self.desk(id).and_then(|desk| self.commands.held_in(desk));
                let asked = asked.cloned();
                return asked.map_or_else(Vec::new, |asked| self.asks_of_folder(now, id, asked));
            }
            ATTACH => return vec![Effect::ChooseFiles(id), Effect::SaveWork],
            ASIDE => {
                let Some(desk) = self.desk_mut(id) else {
                    return Vec::new();
                };
                let asks = Draft {
                    text: rest.to_owned(),
                    files: if rest.is_empty() {
                        Vec::new()
                    } else {
                        std::mem::take(&mut desk.draft.files)
                    },
                    ..Draft::default()
                };
                return self.ask_on_side(now, id, asks);
            }
            _ if SKILL.contains(&name) => return self.use_skill(now, id, rest),
            _ => {}
        }
        if let Some(choice) = chosen(self, id, name, rest) {
            return threads::update(self, now, choice).effects;
        }
        // What was meant is not clear: all of it is in what opens.
        if let Some(desk) = self.desk_mut(id)
            && !rest.is_empty()
        {
            desk.draft.change(rest.to_owned());
        }
        let opens = match name {
            PERMISSION => Effect::OpenPermissions(id),
            EFFORT => Effect::OpenSetup(id, Choice::Effort),
            _ => Effect::OpenSetup(id, Choice::Model),
        };
        vec![opens, Effect::SaveWork]
    }

    /// Puts an empty thread like `id` in the place of its tab. That one
    /// stays in the sidebar and goes on with what it does. The new one is
    /// told `text`, if there is any, with the files that were to go along;
    /// else what is in the message box is its draft.
    fn begin_another(&mut self, now: Millis, id: ThreadId, text: &str) -> Vec<Effect> {
        let old = Tab::Thread(id);
        let (Some(window), Some(desk)) = (self.windows.window_of(old), self.desk_mut(id)) else {
            return Vec::new();
        };
        // What was there already comes along, and is not sent.
        let mut draft = desk.draft.take();
        draft.aim = Aimed::default();
        if !text.is_empty() {
            draft.change(text.to_owned());
        }
        let desk = Desk {
            draft: Draft::default(),
            setup: desk.setup.clone(),
            project: desk.project,
        };
        let another = self.add_thread(desk, now);
        self.speak_on(id, another);
        let new = Tab::Thread(another);
        let mut effects = self.arrange(window, TabMessage::Replace { old, new });
        effects.push(Effect::FocusComposer(another));
        if let Some(desk) = self.desk_mut(another) {
            desk.draft = draft;
        }
        effects.push(Effect::SaveWork);
        // As if it were typed there: it may be a command too.
        if !text.is_empty() {
            let sent = threads::update(self, now, ThreadMessage::Sent(another));
            effects.extend(sent.effects);
        }
        effects
    }

    /// `/skill omarchy do it` is `/skill:omarchy do it`. Without the name of
    /// one, the message box is left at where theirs begin: the menu has them.
    fn use_skill(&mut self, now: Millis, id: ThreadId, rest: &str) -> Vec<Effect> {
        let text = format!("/{SKILLS}{rest}");
        let is_one = find(self, id, command_in(&text).0).is_some();
        let Some(desk) = self.desk_mut(id) else {
            return Vec::new();
        };
        if is_one {
            let files = std::mem::take(&mut desk.draft.files);
            let draft = Draft {
                text,
                files,
                ..Draft::default()
            };
            return self.send(now, id, draft, Way::Set, Aim::Message);
        }
        // As if it were typed there: that opens the menu.
        let written = Written {
            over: Some(0..field::units(&desk.draft.text)),
            text,
            caret: None,
            takes_keyboard: true,
        };
        vec![Effect::FocusComposer(id), Effect::Write(id, written)]
    }
}

/// The model that `words` clearly names: by its whole name, or as the only
/// one with all of them in it, of those of the provider in use or of all.
fn named(model: &Model, agent: Agent, in_use: &str, words: &str) -> Option<SharedString> {
    if words.is_empty() {
        return None;
    }
    let provider = |selector: &str| selector.split('/').next().map(str::to_owned);
    let models = &model.offers.of(agent).catalog.models;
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

/// What `words` after the command `name` choose for the thread, where they
/// are understood as a whole.
fn chosen(model: &Model, id: ThreadId, name: &str, words: &str) -> Option<ThreadMessage> {
    let setup = &model.desk(id)?.setup;
    let (agent, in_use) = (setup.agent, &setup.model);
    let words = words.to_lowercase();
    if words.contains('\n') {
        return None;
    }
    match name {
        EFFORT => {
            let effort = Effort::from_slug(&words)?;
            let offered = catalog::efforts(model, agent, in_use).contains(&effort);
            offered.then_some(ThreadMessage::EffortChosen(id, effort))
        }
        PERMISSION => {
            let permission = Permission::from_slug(&words)?;
            let offered = agent.permissions().contains(&permission);
            offered.then_some(ThreadMessage::PermissionChosen(id, permission))
        }
        _ => named(model, agent, in_use, &words).map(|of| ThreadMessage::ModelChosen(id, of)),
    }
}

/// The thread, where what is typed in it may be a command: not for one that
/// works for another.
fn commanded(model: &Model, thread: ThreadId) -> Option<&Thread> {
    let of = model.threads.get(&thread)?;
    of.parent.is_none().then_some(of)
}

/// What is asked where every message is a question on the side: the command
/// for one need not stand before it.
pub(super) fn asked(mut draft: Draft) -> Draft {
    let (name, rest) = command_in(draft.text.trim_start());
    if name == ASIDE {
        draft.text = rest.trim_start().to_owned();
    }
    draft
}

/// The command of the app's own that is typed in the thread, and what
/// follows it; none where that makes it a message, which only begins like
/// one.
pub(super) fn own(model: &Model, thread: ThreadId) -> Option<(String, String)> {
    own_of(model, thread, &commanded(model, thread)?.desk.draft.whole())
}

/// The same of a `text` that is not typed there.
pub(super) fn own_of(model: &Model, thread: ThreadId, text: &str) -> Option<(String, String)> {
    let (name, rest) = command_in(text.trim_start());
    let rest = rest.trim();
    let few = !rest.contains('\n') && rest.split_whitespace().count() <= FEW;
    let is = match name {
        NEW | CLEAR => true,
        STOP | ATTACH => rest.is_empty(),
        CODE => {
            let held = model.desk(thread).and_then(|of| model.commands.held_in(of));
            rest.is_empty() && held.is_some()
        }
        ASIDE => side_questions::can_ask(model, thread),
        _ if SKILL.contains(&name) => {
            let skill = rest.split_whitespace().next().unwrap_or_default();
            few || find(model, thread, &format!("{SKILLS}{skill}")).is_some()
        }
        _ => is_own(name) && (few || chosen(model, thread, name, rest).is_some()),
    };
    is.then(|| (name.to_owned(), rest.to_owned()))
}

/// What sending what is typed does, where that is one of the app's own.
pub(super) enum Does {
    /// The app carries it out at once.
    AtOnce,
    /// The agent is told to use a skill, as with a message.
    Skill,
}

pub(super) fn does(model: &Model, thread: ThreadId) -> Option<Does> {
    let (name, rest) = own(model, thread)?;
    let skill = command_in(&format!("/{SKILLS}{rest}")).0.to_owned();
    let uses_one = SKILL.contains(&name.as_str()) && find(model, thread, &skill).is_some();
    Some(if uses_one { Does::Skill } else { Does::AtOnce })
}

fn is_own(name: &str) -> bool {
    [NEW, CLEAR, EFFORT, PERMISSION, ATTACH, STOP, ASIDE].contains(&name)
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
    let of = commanded(model, thread)?;
    let draft = &of.desk.draft;
    if of.asks().is_none() {
        return refusal_of(model, thread, draft);
    }
    // An answer may look like what the agent knows, and is one then. One of
    // the app's own is none, not even where it can do nothing.
    let whole = draft.whole();
    let (name, _) = command_in(whole.trim_start());
    if !is_own(name) {
        return None;
    }
    refusal_of(model, thread, draft).or_else(|| {
        let why = format!("/{name} is a command of 618code, and no answer.");
        let does_nothing = own(model, thread).is_none();
        does_nothing.then(|| Refusal::For(why.into()))
    })
}

/// The same of a message that is not typed there.
pub(super) fn refusal_of(model: &Model, thread: ThreadId, draft: &Draft) -> Option<Refusal> {
    if !draft.begins_with_slash() {
        return None;
    }
    let whole = draft.whole();
    let mut text = whole.trim();
    let (mut name, mut rest) = command_in(text);
    // What follows that is typed in another.
    while [NEW, CLEAR].contains(&name) {
        text = rest.trim_start();
        (name, rest) = command_in(text);
    }
    let desk = model.desk(thread)?;
    if name == ASIDE && model.computer.is_some() {
        let why = "Questions on the side can only be asked at the computer.";
        return Some(Refusal::For(why.into()));
    }
    if name == ASIDE
        && !side_questions::can_ask(model, thread)
        && desk.setup.agent.can(Ability::AskOnSide)
    {
        let why = "There is nothing to ask about yet.";
        return Some(Refusal::For(why.into()));
    }
    if name.is_empty() || (is_own(name) && name != ASIDE) {
        return None;
    }
    if name == SKILLS {
        return Some(Refusal::Unfinished);
    }
    let mut refused = desk.setup.agent.refused().iter();
    if let Some((_, instead)) = refused.find(|(names, _)| names.contains(&name)) {
        let why = format!("/{name} is not used here. {instead}");
        return Some(Refusal::For(why.into()));
    }
    let known = model.commands.known_in(desk)?;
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

/// The command that is typed in the thread, where that is the agent's own or
/// one it is known to refuse.
pub(super) fn of_agent(model: &Model, thread: ThreadId) -> Option<String> {
    let of = commanded(model, thread)?;
    let whole = of.desk.draft.whole();
    let (name, _) = command_in(whole.trim_start());
    let mut refused = of.desk.setup.agent.refused().iter();
    let is = !name.is_empty()
        && !is_own(name)
        && (find(model, thread, name).is_some() || refused.any(|(names, _)| names.contains(&name)));
    is.then(|| name.to_owned())
}

/// What the agent knows as `name` in the thread's folder.
pub(super) fn find<'a>(model: &'a Model, thread: ThreadId, name: &str) -> Option<&'a Slash> {
    let known = model.commands.known_in(model.desk(thread)?)?;
    known.offered.iter().find(|of| of.name == *name)
}

// Selects.

/// All that was told of any folder.
pub(super) fn known(model: &Model) -> impl Iterator<Item = (ProjectId, Agent, &Slashes)> {
    let known = model.commands.known.iter();
    known.map(|(&(project, agent), slashes)| (project, agent, slashes))
}

/// Whether what the agent of the thread knows is still to be told.
pub(super) fn is_asked(model: &Model, thread: ThreadId) -> bool {
    let of = model.desk(thread);
    of.is_some_and(|of| model.commands.is_asked((of.project, of.setup.agent)))
}

/// Those that can be used in the thread: the app's first, then the agent's,
/// then skills.
pub(crate) fn of(model: &Model, thread: ThreadId) -> Vec<Command> {
    let Some(of) = commanded(model, thread) else {
        return Vec::new();
    };
    let about = "Begin another like this one in its place";
    let mut all = vec![Command::own(NEW, about, "")];
    // The same by its other name, for who looks for that.
    let (typed, _) = command_in(of.desk.draft.text.trim_start());
    if !typed.is_empty() && CLEAR.starts_with(typed) {
        all.push(Command::own(CLEAR, about, ""));
    }
    all.extend([
        Command::own(MODEL[0], "Choose the model", ""),
        Command::own(EFFORT, "Set how long the model thinks", "how long"),
    ]);
    if of.desk.setup.agent.permissions().len() > 1 {
        all.push(Command::own(
            PERMISSION,
            "Set what it may do without asking",
            "what it may do",
        ));
    }
    let known = model.commands.known_in(&of.desk);
    // What goes to the agent would be the answer to its question.
    let known = known.filter(|_| of.asks().is_none());
    let offered = known.map_or(&[][..], |known| &known.offered);
    if offered.iter().any(|of| of.skill) {
        all.push(Command::own(SKILL[0], "See the skills", ""));
    }
    all.push(Command::own(ATTACH, "Attach files", ""));
    if of.status.in_turn() {
        all.push(Command::own(STOP, "Stop the turn", ""));
    }
    if model.commands.held_in(&of.desk).is_some() {
        let about = "Decide on this folder's own code to see the rest";
        all.push(Command::own(CODE, about, ""));
    }
    if side_questions::can_ask(model, thread) {
        let about = "Ask about this thread on the side, without telling it";
        all.push(Command::own(ASIDE, about, "a question"));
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
        EFFORT => catalog::efforts(model, setup.agent, &setup.model)
            .into_iter()
            .map(|of| choice(of.slug(), of.label(), setup.effort == of))
            .collect(),
        PERMISSION => setup
            .agent
            .permissions()
            .iter()
            .map(|of| choice(of.slug(), of.label(), setup.permission == *of))
            .collect(),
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
