//! The skills and MCP servers an agent has beside its own tools, as the page
//! of them shows them: whence each comes, whether it is on for all folders
//! and in the one that is looked at, and what is being changed.
//!
//! All of it is the agent's to know and to keep. Every change goes to it,
//! and what it says there is after that is what shows: nothing is taken for
//! done before. One change goes at a time.
//!
//! What is given to a server, its environment or its headers, passes through
//! here on its way and stays in no state: only the names of it do.

pub(crate) mod typed;

use std::collections::HashMap;

use nsh_core::prelude::SharedString;

use super::catalog::Asked;
use super::voice::engines::Secret;
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach};
use crate::agent::{Ability, Agent};

/// A second press within this many milliseconds is of a double one, and does
/// not mean what the first one asks.
const DOUBLE: Millis = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Skill,
    Server,
}

/// What a thing is there for, or a change is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Every folder.
    All,
    /// The one that is looked at.
    Folder,
}

/// Two of a name may be there, from different places.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ItemId {
    pub(crate) kind: Kind,
    pub(crate) name: SharedString,
    /// The file it is in.
    pub(crate) path: SharedString,
}

/// Why something is off that no switch of the folder's own turned off.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Why {
    /// There is nothing to say.
    Plain,
    /// It is off for all folders, and can be turned on only for them.
    OffForAll,
    /// The switches do not decide it, but this.
    Other(SharedString),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub(crate) id: ItemId,
    /// What a skill is for; empty for a server.
    pub(crate) about: SharedString,
    pub(crate) level: Scope,
    /// The tool or the plugin it was made for; empty for the agent's own.
    pub(crate) by: SharedString,
    /// Whether it is on for all folders; none for what is only in this one.
    pub(crate) everywhere: Option<bool>,
    /// Whether a thread that begins in the folder gets it.
    pub(crate) here: bool,
    pub(crate) why: Why,
    /// What goes as it is removed, where it was added where the app adds, by
    /// the app or by hand.
    pub(crate) goes: Option<Goes>,
    /// How a server is reached, with nothing in it that may be a key.
    pub(crate) reached: SharedString,
    /// The names of what it is given: its environment, or its headers.
    pub(crate) given: Vec<SharedString>,
}

/// What goes as something is removed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Goes {
    /// What the file has of a server, for good.
    Entry,
    /// The folder of a skill, to the system's trash.
    Folder {
        path: SharedString,
        /// Where that is, if a link is on the way; empty for none.
        leads: SharedString,
        /// It is a link itself, and only that goes.
        link: bool,
        /// It is a repository of its own.
        repository: bool,
    },
}

impl Goes {
    /// What the second press does, in words.
    pub(crate) fn says(&self, id: &ItemId) -> String {
        match self {
            Self::Entry => format!(
                "Press again to take it out of {}, with the values it has there. That cannot be \
                 undone.",
                id.path
            ),
            Self::Folder {
                path,
                leads,
                link,
                repository,
            } => {
                let mut says = format!("Press again to move {path} to the trash.");
                if *link {
                    says += &format!(" It is a link: {leads} stays.");
                } else if !leads.is_empty() {
                    says += &format!(" A link is on the way: what goes is {leads} itself.");
                }
                if *repository && !*link {
                    says += " It is a git repository, and goes with its history.";
                }
                says
            }
        }
    }
}

/// How a new server is reached.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum How {
    /// A program and its arguments.
    Command(Vec<String>),
    Address(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NewServer {
    pub(crate) name: String,
    pub(crate) how: How,
    /// Its environment, or its headers.
    pub(crate) given: Vec<(String, Secret)>,
}

/// What the agent is asked, or told to do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    List,
    Turn {
        item: ItemId,
        scope: Scope,
        on: bool,
    },
    Remove(ItemId, Goes),
    /// The folder or the file at this path is to be copied to the others.
    AddSkill {
        from: String,
        scope: Scope,
    },
    AddServer {
        server: NewServer,
        scope: Scope,
        /// The folder the user was told of, whichever is looked at by now.
        project: Option<ProjectId>,
    },
    /// The server of this name is to be started once, to see that it answers.
    Check(SharedString),
}

impl Ask {
    const fn changes(&self) -> bool {
        !matches!(self, Self::List | Self::Check(_))
    }
}

/// What is asked, and in which folder; none for what holds for all.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Order {
    pub(crate) agent: Agent,
    pub(crate) project: Option<ProjectId>,
    /// Counts the lists that were asked for: only the last one's is shown.
    pub(crate) run: u32,
    pub(crate) ask: Ask,
}

/// What came of trying a server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Check {
    Tries,
    /// It answered, and has this many tools.
    Tools(u32),
    Failed(SharedString),
}

/// What the agent answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Told {
    /// All there are now, and what is wrong with their files.
    Items(Vec<Item>, Vec<SharedString>),
    /// Nothing is removed yet: the folder at this path is to go to the trash.
    ToTrash(String),
    Checked(Check),
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The folder that is looked at; none while there is none.
    pub(crate) project: Option<ProjectId>,
    pub(crate) asked: Asked,
    pub(crate) items: Vec<Item>,
    pub(crate) problems: Vec<SharedString>,
    /// The change that is being made.
    pub(crate) doing: Option<Ask>,
    /// Why the last one was not.
    pub(crate) refused: Option<SharedString>,
    /// What came of trying the servers in this folder, by their names.
    checks: HashMap<SharedString, Check>,
    /// Counts what was added: the form of it is done with then.
    pub(crate) added: u32,
    run: u32,
    /// A list is on its way, and whether one more is wanted after it.
    pub(crate) looking: bool,
    again: bool,
    /// What asks to be removed, and since when.
    removing: Option<(ItemId, Millis)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The page shows, or is to look again.
    Wanted,
    FolderChosen(ProjectId),
    /// The user wants this done.
    Asked(Ask),
    /// The first press asks, a second one means it.
    RemovePressed(ItemId),
    /// The pointer left what asks.
    RemoveLeft,
    Answered(Order, Result<Told, SharedString>),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match (message, agent(model)) {
        // Whoever runs the threads by now: what was asked is over.
        (Message::Answered(order, answer), _) => {
            let agent = order.agent;
            // One that was refused may be done in part.
            let changed = order.ask.changes();
            let effects = model.skills.answered(order, answer);
            if changed {
                // What can be typed after a slash is not what it was.
                model.commands.forget(agent);
            }
            effects.into()
        }
        (_, None) => Reach::Nothing.into(),
        (Message::Wanted, Some(agent)) => {
            let there = |id: ProjectId| model.project(id).is_some();
            if !model.skills.project.is_some_and(there) {
                let project = last_folder(model);
                model.skills.look_in(project);
            }
            Vec::from_iter(model.skills.list(agent)).into()
        }
        (Message::FolderChosen(project), Some(agent)) => {
            let skills = &mut model.skills;
            if skills.project == Some(project) {
                return Reach::Nothing.into();
            }
            skills.look_in(Some(project));
            Vec::from_iter(skills.list(agent)).into()
        }
        (Message::Asked(ask), Some(agent)) => model.skills.ask(agent, ask),
        (Message::RemovePressed(id), Some(agent)) => {
            let Some(goes) = item(model, &id).and_then(|of| of.goes.clone()) else {
                return Reach::Nothing.into();
            };
            let skills = &mut model.skills;
            let asked = skills.removing.take().filter(|(of, _)| *of == id);
            match asked {
                Some((_, at)) if now - at >= DOUBLE => skills.ask(agent, Ask::Remove(id, goes)),
                asked => {
                    let since = asked.map_or(now, |(_, at)| at);
                    skills.removing = Some((id, since));
                    Reach::Model.into()
                }
            }
        }
        (Message::RemoveLeft, Some(_)) => match model.skills.removing.take() {
            Some(_) => Reach::Model.into(),
            None => Reach::Nothing.into(),
        },
    }
}

impl State {
    fn ask(&mut self, agent: Agent, ask: Ask) -> Outcome {
        // The one before it may change what this one is about.
        if ask.changes() && self.doing.is_some() {
            return Reach::Nothing.into();
        }
        match &ask {
            Ask::Check(name) => {
                if self.checks.get(name) == Some(&Check::Tries) {
                    return Reach::Nothing.into();
                }
                self.checks.insert(name.clone(), Check::Tries);
            }
            Ask::List => {}
            _ => {
                self.refused = None;
                self.doing = Some(ask.clone());
            }
        }
        vec![self.order(agent, ask)].into()
    }

    fn look_in(&mut self, project: Option<ProjectId>) {
        self.project = project;
        self.asked = Asked::Waiting;
        self.items.clear();
        self.problems.clear();
        self.checks.clear();
        self.refused = None;
        self.removing = None;
    }

    /// Asks for the list, once the one that is on its way is there: each is a
    /// process.
    fn list(&mut self, agent: Agent) -> Option<Effect> {
        self.run += 1;
        if self.looking {
            self.again = true;
            return None;
        }
        self.looking = true;
        Some(self.order(agent, Ask::List))
    }

    fn order(&self, agent: Agent, ask: Ask) -> Effect {
        let project = match &ask {
            Ask::AddServer { project, .. } => *project,
            _ => self.project,
        };
        Effect::Skills(Order {
            agent,
            project,
            run: self.run,
            ask,
        })
    }

    fn answered(&mut self, order: Order, answer: Result<Told, SharedString>) -> Vec<Effect> {
        let Order {
            agent,
            project,
            run,
            ask,
        } = order;
        let here = project == self.project;
        match ask {
            Ask::Check(name) => {
                let came = match answer {
                    Ok(Told::Checked(came)) => came,
                    Ok(_) => return Vec::new(),
                    Err(why) => Check::Failed(why),
                };
                if here && self.checks.get(&name) == Some(&Check::Tries) {
                    self.checks.insert(name, came);
                }
                Vec::new()
            }
            Ask::List => {
                self.looking = false;
                if std::mem::take(&mut self.again) {
                    return Vec::from_iter(self.list(agent));
                }
                if run != self.run {
                    return Vec::new();
                }
                match answer {
                    Ok(told) => self.take(told),
                    // What showed before may not be so any more.
                    Err(why) => {
                        self.items.clear();
                        self.problems.clear();
                        self.asked = Asked::Failed(why);
                    }
                }
                Vec::new()
            }
            change => {
                self.doing = None;
                let refused = answer.is_err();
                match answer {
                    Err(why) => self.refused = Some(why),
                    Ok(told) if here => {
                        // A list that is on its way may be from before this.
                        self.run += 1;
                        self.take(told);
                    }
                    Ok(_) => {}
                }
                if refused {
                    // A part of it may be done.
                    return Vec::from_iter(self.list(agent));
                }
                let mut effects = Vec::new();
                match change {
                    Ask::AddSkill { .. } => self.added += 1,
                    Ask::AddServer { server, .. } => {
                        self.added += 1;
                        let name = SharedString::from(server.name);
                        // The user was told that it runs now.
                        if here && self.is_on(&name) {
                            self.checks.insert(name.clone(), Check::Tries);
                            effects.push(self.order(agent, Ask::Check(name)));
                        }
                    }
                    // It may be another one that has the name now.
                    Ask::Turn { item, .. } | Ask::Remove(item, _) => {
                        self.checks.remove(&item.name);
                    }
                    Ask::List | Ask::Check(_) => {}
                }
                if !here {
                    effects.extend(self.list(agent));
                }
                effects
            }
        }
    }

    fn take(&mut self, told: Told) {
        if let Told::Items(items, problems) = told {
            self.items = items;
            self.problems = problems;
            self.asked = Asked::Told;
        }
    }

    fn is_on(&self, server: &SharedString) -> bool {
        let mut servers = self.items.iter().filter(|of| of.id.kind == Kind::Server);
        servers.any(|of| of.here && of.id.name == *server)
    }
}

/// The folder of the thread used last, or else the first there is.
fn last_folder(model: &Model) -> Option<ProjectId> {
    let recent = model.recent.first().and_then(|&id| model.desk(id));
    let recent = recent.map(|desk| desk.project);
    let there = recent.filter(|&id| model.project(id).is_some());
    there.or_else(|| model.projects.first().map(|project| project.id))
}

// Selects.

/// The agent whose skills are managed: one a profile runs. Without one there
/// is no page of them.
pub(crate) fn agent(model: &Model) -> Option<Agent> {
    let mut agents = Agent::ALL.into_iter();
    agents.find(|agent| {
        let runs = |of: &super::settings::Profile| of.agent == *agent;
        agent.can(Ability::ManageSkills) && model.settings.profiles.iter().any(runs)
    })
}

/// Those of this kind, as they are listed.
pub(crate) fn ids(model: &Model, kind: Kind) -> Vec<ItemId> {
    let items = model.skills.items.iter().map(|of| &of.id);
    items.filter(|id| id.kind == kind).cloned().collect()
}

pub(crate) fn item<'a>(model: &'a Model, id: &ItemId) -> Option<&'a Item> {
    model.skills.items.iter().find(|of| of.id == *id)
}

/// What the folder that is looked at is called.
pub(crate) fn folder(model: &Model) -> Option<SharedString> {
    let project = model.project(model.skills.project?)?;
    Some(project.name.clone())
}

/// What a second press would do to it, while it asks for one.
pub(crate) fn asks_to_go(model: &Model, id: &ItemId) -> Option<String> {
    let (of, _) = model.skills.removing.as_ref()?;
    let goes = item(model, id)?.goes.as_ref()?;
    (of == id).then(|| goes.says(id))
}

/// What came of trying the server, while it is on.
pub(crate) fn check(model: &Model, id: &ItemId) -> Option<Check> {
    item(model, id).filter(|of| of.here)?;
    model.skills.checks.get(&id.name).cloned()
}

#[cfg(test)]
mod tests;
