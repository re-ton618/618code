//! What the views read of the model, where more than one of them does.
//! Each is a function of the model, for [`crate::store::Store::select`]:
//! its readers are drawn again only when what it returns differs, so it
//! returns no more than they show.

use nsh_core::prelude::SharedString;

use super::catalog;
use super::chrome::Group;
use super::conversation::EntryKind;
use super::folders;
use super::settings::{InTouch, ProfileId};
use super::side_questions;
use super::tabs::Kind;
use super::thread::{Status, one_line};
use super::windows::{Region, Window};
use super::{Desk, Millis, Model, ProjectId, Thread, ThreadId, WindowId, computer, subagents};
use crate::agent::{Agent, Permission};
use crate::{format, plain};

/// A thread as a row, a tab or a cell shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ThreadLine {
    pub(crate) title: SharedString,
    pub(crate) status: Status,
    /// Whom it is with ([`called`]).
    pub(crate) agent: SharedString,
    pub(crate) project: SharedString,
    /// What it does now, or what came of what it did last. At rest it is
    /// idle, however it came to that: after a restart nobody knows.
    pub(crate) doing: SharedString,
}

impl ThreadLine {
    /// Its state in a word or two, the same wherever it is told.
    pub(crate) fn state(&self) -> SharedString {
        match self.status {
            Status::Idle => self.doing.clone(),
            status => status.label().into(),
        }
    }
}

/// The default for a thread that is gone: a row of it is about to go too.
pub(crate) fn line(model: &Model, id: ThreadId) -> ThreadLine {
    let Some(thread) = model.threads.get(&id) else {
        return ThreadLine::default();
    };
    ThreadLine {
        title: thread.title.clone(),
        status: thread.status,
        agent: called(model, id),
        project: model
            .project(thread.desk.project)
            .map(|project| project.name.clone())
            .unwrap_or_default(),
        doing: if thread.status == Status::Idle && thread.begun() {
            Status::Idle.label().into()
        } else {
            thread.doing.clone()
        },
    }
}

/// Since when what a thread does now goes on, and whether that is a turn:
/// a turn is told to the second, anything else roughly.
pub(crate) fn since(model: &Model, id: ThreadId) -> Option<(Millis, bool)> {
    let thread = model.threads.get(&id)?;
    Some(match thread.turn_began {
        Some(began) if thread.status == Status::Running => (began, true),
        _ => (thread.changed_at, false),
    })
}

/// What a tab is called.
pub(crate) fn tab_title(model: &Model, kind: Kind) -> SharedString {
    match kind {
        Kind::Thread(id) => match side_questions::about(model, id) {
            Some(about) => format!("Aside: {about}").into(),
            None => {
                let thread = model.threads.get(&id).map(|of| of.title.clone());
                let unread = || Some(model.unread.title(id)?.to_owned().into());
                thread.or_else(unread).unwrap_or_default()
            }
        },
        Kind::Settings => "Settings".into(),
        Kind::Agents => "Agents".into(),
        Kind::File(id) => folders::open(model, id)
            .map(folders::title)
            .unwrap_or_default(),
        Kind::Usage => "Usage".into(),
        Kind::Capri => "Capri".into(),
    }
}

/// How many threads run, and how many wait for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Counts {
    pub(crate) running: usize,
    pub(crate) waiting: usize,
}

pub(crate) fn counts(model: &Model) -> Counts {
    let mut counts = Counts::default();
    for thread in listed(model) {
        counts.running += usize::from(thread.status == Status::Running);
        counts.waiting += usize::from(thread.status.awaits_user());
    }
    counts
}

/// How many threads are at work while a phone is to stay in touch though the user
/// looks at something else; none while it is not.
pub(crate) fn stays_in_touch(model: &Model) -> Option<usize> {
    model.computer.as_ref()?.paired.as_ref()?;
    let at_work = own(model).filter(|of| of.status.in_turn()).count();
    let stays = match model.settings.in_touch {
        InTouch::WhileWorking => at_work > 0,
        InTouch::Always => true,
        InTouch::WhileOpen => false,
    };
    stays.then_some(at_work)
}

/// Whether the phone is to stay in touch for no longer than an agent works.
pub(crate) fn rests_with_the_agents(model: &Model) -> bool {
    let paired = |of: &super::computer::State| of.paired.is_some();
    model.settings.in_touch == InTouch::WhileWorking && model.computer.as_ref().is_some_and(paired)
}

/// The threads by project, as the sidebar lists them: the projects in
/// their order, the threads of each by their [`Group`] and in it as they
/// were begun, so that a row only moves as its thread's state changes.
pub(crate) fn by_project(model: &Model) -> Vec<(ProjectId, Vec<ThreadId>)> {
    model
        .projects
        .iter()
        .map(|project| {
            let mut threads: Vec<_> = listed(model)
                .filter(|thread| thread.desk.project == project.id)
                .collect();
            threads.sort_by_key(|thread| Group::of(thread.status));
            (project.id, threads.iter().map(|thread| thread.id).collect())
        })
        .collect()
}

/// The threads that are the user's own and not archived, out of the way or
/// not: those that may be at work.
pub(super) fn own(model: &Model) -> impl Iterator<Item = &Thread> {
    let all = model.threads.values();
    all.filter(|thread| thread.parent.is_none() && !thread.archived)
}

/// Those of them that are to be seen. What is out of the way may be at work
/// all the same.
pub(super) fn listed(model: &Model) -> impl Iterator<Item = &Thread> {
    let all = model.threads.values();
    all.filter(|thread| thread.is_listed())
}

/// The tab in front in a window.
pub(crate) fn focused(model: &Model, window: WindowId) -> Option<Kind> {
    model.windows.get(window).and_then(|of| of.tabs.focus())
}

/// The thread a window is about: the one in front, or the one that this
/// works for; behind another kind of tab, or one with nothing in it here, the
/// one used last of those open there.
pub(crate) fn current(model: &Model, window: WindowId) -> Option<ThreadId> {
    let here = |&id: &ThreadId| model.windows.window_of(Kind::Thread(id)) == Some(window);
    focused(model, window)
        .and_then(Kind::thread)
        .map(|id| subagents::top(model, id))
        .filter(|id| model.threads.contains_key(id))
        .or_else(|| model.recent.iter().copied().find(here))
}

/// What is to be told to the thread, its pastes unfolded.
pub(crate) fn unsent(model: &Model, id: ThreadId) -> String {
    let desk = model.desk(id);
    desk.map(|desk| desk.draft.whole().into_owned())
        .unwrap_or_default()
}

/// What is typed for the thread.
pub(crate) fn draft(model: &Model, id: ThreadId) -> String {
    model
        .desk(id)
        .map(|desk| desk.draft.text.clone())
        .unwrap_or_default()
}

/// What is typed in a thread in which nothing was said yet, in one line: that
/// is all there is to know it by.
pub(crate) fn typed_first(model: &Model, id: ThreadId) -> Option<SharedString> {
    let thread = model.threads.get(&id).filter(|thread| !thread.begun())?;
    let typed = one_line(&thread.desk.draft.in_short());
    (!typed.is_empty()).then(|| typed.into())
}

/// Whether the message box of the thread holds something unsent while no
/// window has it in front, where the user sees that themselves.
pub(crate) fn is_drafted(model: &Model, id: ThreadId) -> bool {
    let front = |window: &Window| window.tabs.focus() == Some(Kind::Thread(id));
    let drafted = model.desk(id).is_some_and(|desk| !desk.draft.is_empty());
    drafted && !model.windows.iter().any(front)
}

pub(crate) fn status(model: &Model, id: ThreadId) -> Status {
    let thread = model.threads.get(&id);
    thread.map(|thread| thread.status).unwrap_or_default()
}

/// The agent that answers in a thread, to ask what it can do.
pub(crate) fn agent(model: &Model, id: ThreadId) -> Agent {
    model
        .desk(id)
        .map_or_else(Agent::default, |desk| desk.setup.agent)
}

/// Whom the user is with in a thread, by name: its profile or, where that is
/// gone or another agent's by now, its agent.
pub(crate) fn called(model: &Model, id: ThreadId) -> SharedString {
    let Some(thread) = model.threads.get(&id) else {
        return SharedString::default();
    };
    model.profile_of(thread).map_or_else(
        || thread.desk.setup.agent.name().into(),
        |profile| profile.name.clone(),
    )
}

/// The profile that is chosen for a thread, as long as it is its agent's.
pub(crate) fn profile(model: &Model, id: ThreadId) -> Option<ProfileId> {
    let profile = model.profile_of(model.threads.get(&id)?)?;
    Some(profile.id)
}

/// What answers in a thread: the model, and its effort.
pub(crate) fn runs_on(model: &Model, id: ThreadId) -> (SharedString, SharedString) {
    let Some(Desk { setup, .. }) = model.desk(id) else {
        return Default::default();
    };
    let name = catalog::name(model, setup.agent, &setup.model);
    (name, setup.effort.label().into())
}

/// What the agent of a thread may do without asking.
pub(crate) fn permission(model: &Model, id: ThreadId) -> Permission {
    let desk = model.desk(id);
    desk.map_or_else(Permission::default, |desk| desk.setup.permission)
}

/// The folder a thread works in, from the root on.
pub(crate) fn folder(model: &Model, id: ThreadId) -> Option<SharedString> {
    let project = model.project(model.desk(id)?.project)?;
    Some(project.folder.clone())
}

/// Where a thread works: the project, and its branch or, without one, where
/// that is; empty until it is known which of the two.
pub(crate) fn works_in(model: &Model, id: ThreadId) -> (SharedString, SharedString) {
    let Some(desk) = model.desk(id) else {
        return Default::default();
    };
    let Some(project) = model.project(desk.project) else {
        return Default::default();
    };
    let under = match &project.branch {
        Some(branch) if branch.is_empty() => format::path(&project.folder),
        branch => branch.clone().unwrap_or_default(),
    };
    (project.name.clone(), under)
}

/// Every profile a thread can begin with, by its name.
pub(crate) fn profiles(model: &Model) -> Vec<(ProfileId, SharedString)> {
    let profiles = model.settings.profiles.iter();
    profiles.map(|of| (of.id, of.name.clone())).collect()
}

/// Every project, by its name.
pub(crate) fn projects(model: &Model) -> Vec<(ProjectId, SharedString)> {
    let projects = model.projects.iter();
    projects.map(|of| (of.id, of.name.clone())).collect()
}

pub(crate) fn shows_sidebar(model: &Model, window: WindowId, region: Region) -> bool {
    let window = model.windows.get(window);
    window.is_some_and(|window| window.sidebar(region).is_shown())
}

/// How much of the model's context the thread takes, from 0 to 1.
pub(crate) fn context_share(model: &Model, id: ThreadId) -> Option<f32> {
    let thread = model.threads.get(&id)?;
    let setup = &thread.desk.setup;
    let context = catalog::offered(model, setup.agent, &setup.model)?.context;
    Some((thread.context_used as f32 / context as f32).min(1.0))
}

/// The last line a thread's agent wrote ([`plain::last_line`]), for an
/// overview of it. It grows as text streams in: read it with
/// [`crate::store::Store::last_line`], which follows that.
pub(crate) fn last_line(model: &Model, id: ThreadId) -> SharedString {
    if let Some(says) = computer::says(model, id) {
        return says;
    }
    let thread = model.threads.get(&id);
    thread.map(last_line_of).unwrap_or_default()
}

pub(super) fn last_line_of(thread: &Thread) -> SharedString {
    thread
        .conversation
        .iter()
        .rev()
        .find_map(|(_, entry)| match &entry.kind {
            EntryKind::Assistant { text, .. } => plain::last_line(text),
            _ => None,
        })
        .unwrap_or_default()
}
