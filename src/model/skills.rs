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

use std::collections::HashMap;

use nsh_core::prelude::SharedString;

use super::catalog::Asked;
use super::voice::engines::Secret;
use super::{Effect, Model, Outcome, ProjectId, Reach};
use crate::agent::{Ability, Agent};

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
    /// It was added where the app adds, by the app or by hand.
    pub(crate) removable: bool,
    /// How a server is reached, with nothing in it that may be a key.
    pub(crate) reached: SharedString,
    /// The names of what it is given: its environment, or its headers.
    pub(crate) given: Vec<SharedString>,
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
    Remove(ItemId),
    /// The folder or the file at this path is to be copied to the others.
    AddSkill {
        from: String,
        scope: Scope,
    },
    AddServer {
        server: NewServer,
        scope: Scope,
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
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The page shows, or is to look again.
    Wanted,
    FolderChosen(ProjectId),
    /// The user wants this done.
    Asked(Ask),
    Answered(Order, Result<Told, SharedString>),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let Some(agent) = agent(model) else {
        return Reach::Nothing.into();
    };
    match message {
        Message::Wanted => {
            let there = |id: ProjectId| model.project(id).is_some();
            if !model.skills.project.is_some_and(there) {
                let project = last_folder(model);
                model.skills.look_in(project);
            }
            vec![model.skills.list(agent)].into()
        }
        Message::FolderChosen(project) => {
            let skills = &mut model.skills;
            if skills.project == Some(project) {
                return Reach::Nothing.into();
            }
            skills.look_in(Some(project));
            vec![skills.list(agent)].into()
        }
        Message::Asked(ask) => {
            let skills = &mut model.skills;
            // The one before it may change what this one is about.
            if ask.changes() && skills.doing.is_some() {
                return Reach::Nothing.into();
            }
            match &ask {
                Ask::Check(name) => {
                    if skills.checks.get(name) == Some(&Check::Tries) {
                        return Reach::Nothing.into();
                    }
                    skills.checks.insert(name.clone(), Check::Tries);
                }
                Ask::List => {}
                _ => {
                    skills.refused = None;
                    skills.doing = Some(ask.clone());
                }
            }
            vec![skills.order(agent, ask)].into()
        }
        Message::Answered(order, answer) => {
            let changed = order.ask.changes() && answer.is_ok();
            let effects = model.skills.answered(order, answer);
            if changed {
                // What can be typed after a slash is not what it was.
                model.commands.forget(agent);
            }
            effects.into()
        }
    }
}

impl State {
    fn look_in(&mut self, project: Option<ProjectId>) {
        self.project = project;
        self.asked = Asked::Waiting;
        self.items.clear();
        self.problems.clear();
        self.checks.clear();
        self.refused = None;
    }

    fn list(&mut self, agent: Agent) -> Effect {
        self.run += 1;
        self.order(agent, Ask::List)
    }

    fn order(&self, agent: Agent, ask: Ask) -> Effect {
        Effect::Skills(Order {
            agent,
            project: self.project,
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
                    Ok(Told::Items(..)) => return Vec::new(),
                    Err(why) => Check::Failed(why),
                };
                if here && self.checks.get(&name) == Some(&Check::Tries) {
                    self.checks.insert(name, came);
                }
                Vec::new()
            }
            Ask::List => {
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
                    return vec![self.list(agent)];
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
                    Ask::Turn { item, .. } | Ask::Remove(item) => {
                        self.checks.remove(&item.name);
                    }
                    Ask::List | Ask::Check(_) => {}
                }
                if !here {
                    effects.push(self.list(agent));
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

/// The words of a command as a shell would take them, but that nothing in
/// them is replaced; none where a quote is not closed.
pub(crate) fn words(typed: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = typed.chars();
    while let Some(char) = chars.next() {
        match char {
            ' ' | '\t' | '\n' | '\r' => words.extend(word.take()),
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        end if end == char => break,
                        '\\' if char == '"' => {
                            let next = chars.next()?;
                            if !matches!(next, '"' | '\\' | '$' | '`') {
                                word.push('\\');
                            }
                            word.push(next);
                        }
                        other => word.push(other),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(chars.next()?),
            other => word.get_or_insert_default().push(other),
        }
    }
    words.extend(word);
    Some(words)
}

/// `words` as they could be typed: those with a space in them in quotes.
pub(crate) fn typed(words: &[impl AsRef<str>]) -> String {
    let word = |word: &str| {
        let plain = |char: char| {
            char.is_alphanumeric() || !char.is_ascii() || "_-./:=@%+,~\u{2022}".contains(char)
        };
        if !word.is_empty() && word.chars().all(plain) {
            word.to_owned()
        } else {
            format!("'{}'", word.replace('\'', "'\\''"))
        }
    };
    let words: Vec<_> = words.iter().map(|of| word(of.as_ref())).collect();
    words.join(" ")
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

/// What came of trying the server, while it is on.
pub(crate) fn check(model: &Model, id: &ItemId) -> Option<Check> {
    item(model, id).filter(|of| of.here)?;
    model.skills.checks.get(&id.name).cloned()
}

#[cfg(test)]
mod tests;
