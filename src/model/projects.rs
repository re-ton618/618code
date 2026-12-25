//! The folders the agents work in, which the user adds.

use nsh_core::prelude::SharedString;

use super::settings::ProfileId;
use super::tabs::Kind;
use super::{Effect, Millis, Model, Outcome, Reach, Thread, ThreadId, WindowId, select};
use crate::agent::Trust;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ProjectId(pub(crate) u32);

/// A folder the agents work in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Project {
    pub(crate) id: ProjectId,
    /// The folder's own name.
    pub(crate) name: SharedString,
    /// Where it is, from the root on.
    pub(crate) folder: SharedString,
    /// The branch that is checked out in it, empty where there is none; none
    /// until that was read.
    pub(crate) branch: Option<SharedString>,
    /// What the run button starts, as it is typed into a shell; empty where
    /// the user gave none.
    pub(crate) command: SharedString,
    /// Whether the code that comes with it may run; none where the user was
    /// not asked ([`super::trust`]).
    pub(crate) trust: Option<Trust>,
}

impl Project {
    pub(crate) fn new(id: ProjectId, folder: String) -> Self {
        let name = folder.rsplit(['/', '\\']).find(|part| !part.is_empty());
        Self {
            id,
            name: name.unwrap_or(&folder).to_owned().into(),
            folder: folder.into(),
            branch: None,
            command: SharedString::default(),
            trust: None,
        }
    }
}

/// What a folder is chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// To have it in the list.
    List,
    /// A thread is to begin in it, in this window.
    NewThread(WindowId, Option<ProfileId>),
    /// The thread is to work in it.
    Thread(ThreadId),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The user is to choose a folder.
    Wanted(Purpose),
    /// The user chose this one.
    Chosen(String, Purpose),
    /// The folder leaves the list. Its threads have to be archived first.
    Removed(ProjectId),
    /// What is checked out in these folders.
    BranchesRead(Vec<(SharedString, SharedString)>),
    /// The run button is to start this, or nothing. It starts nothing now.
    CommandGiven(ProjectId, String),
    /// What was said of its code holds no more: the user is asked again.
    AskAgain(ProjectId),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Wanted(purpose) => Outcome {
            reach: Reach::Nothing,
            effects: vec![Effect::ChooseFolder(purpose)],
        },
        Message::Chosen(folder, Purpose::Thread(thread)) if model.computer.is_some() => {
            model.add_folder_there(now, &folder, thread)
        }
        Message::Chosen(folder, purpose) => {
            let known = model.projects.iter().find(|of| of.folder == *folder);
            let id = match known {
                Some(project) => project.id,
                None => {
                    let known = model.projects.iter().map(|project| project.id);
                    let unread = &model.unread;
                    let others = unread.projects().chain(unread.in_projects());
                    let last = known.chain(others).map(|id| id.0).max();
                    let id = ProjectId(last.map_or(0, |last| last + 1));
                    model.projects.push(Project::new(id, folder));
                    id
                }
            };
            let mut effects = vec![Effect::ReadBranches, Effect::SaveWork];
            match purpose {
                Purpose::List => {}
                Purpose::NewThread(window, profile) => {
                    effects.extend(model.start(now, window, profile, Some(id)));
                }
                Purpose::Thread(thread) => model.work_in(thread, id),
            }
            effects.into()
        }
        Message::Removed(id) => {
            if !can_remove(model, id) {
                return Reach::Nothing.into();
            }
            model.projects.retain(|project| project.id != id);
            // Archived, all of them.
            model.threads.retain(|_, thread| thread.desk.project != id);
            let mut effects = vec![Effect::SaveWork];
            for file in model.folders.files_of(id) {
                effects.extend(model.close_everywhere(Kind::File(file)));
            }
            effects.extend(model.end_terminals_of(id));
            model.folders.forget(id);
            effects.into()
        }
        Message::BranchesRead(branches) => {
            let mut reach = Reach::Nothing;
            for (folder, branch) in branches {
                let branch = Some(branch);
                let mut projects = model.projects.iter_mut();
                let project = projects.find(|project| project.folder == folder);
                // It may have been removed meanwhile.
                if let Some(project) = project.filter(|project| project.branch != branch) {
                    project.branch = branch;
                    reach = Reach::Model;
                }
            }
            reach.into()
        }
        Message::AskAgain(id) => model.ask_again(id).into(),
        Message::CommandGiven(id, command) => {
            let Some(command) = command_line(&command) else {
                return Reach::Nothing.into();
            };
            let project = model.projects.iter_mut().find(|project| project.id == id);
            let Some(project) = project.filter(|project| project.command != command) else {
                return Reach::Nothing.into();
            };
            project.command = command;
            model.run_changed(id);
            vec![Effect::SaveWork].into()
        }
    }
}

/// The command that was typed as one line; none where it is several, which
/// joined would be another command.
pub(crate) fn command_line(typed: &str) -> Option<SharedString> {
    let typed = typed.trim();
    // A tab or an escape would be a key to the shell.
    let is_one = !typed.contains(['\n', '\r']);
    is_one.then(|| typed.replace(char::is_control, " ").into())
}

/// How many threads go with the project as it is removed: archived ones.
pub(crate) fn archived(model: &Model, id: ProjectId) -> usize {
    let of = |thread: &&Thread| thread.archived && thread.desk.project == id;
    model.threads.values().filter(of).count()
}

/// Whether every thread of the project is archived.
pub(crate) fn can_remove(model: &Model, id: ProjectId) -> bool {
    let mut listed = model.threads.values().filter(|thread| !thread.archived);
    !listed.any(|thread| thread.desk.project == id) && !has_unread(model, id)
}

/// Whether the project has threads that only a later version of the app can
/// read.
pub(crate) fn has_unread(model: &Model, id: ProjectId) -> bool {
    model.unread.in_projects().any(|of| of == id)
}

/// Whether the sidebar lists nothing under the project.
pub(crate) fn looks_empty(model: &Model, id: ProjectId) -> bool {
    !select::listed(model).any(|thread| thread.desk.project == id)
}

impl Model {
    /// The thread is to work in the project, unless it began in another: its
    /// agent stays where it is.
    pub(super) fn work_in(&mut self, thread: ThreadId, project: ProjectId) {
        if let Some(thread) = self.threads.get_mut(&thread)
            && !thread.begun()
        {
            thread.desk.project = project;
            thread.lets_go_of_folder();
        }
    }
}
