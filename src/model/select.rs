//! What the views read of the model, where more than one of them does.
//! Each is a function of the model, for [`crate::store::Store::select`]:
//! its readers are drawn again only when what it returns differs, so it
//! returns no more than they show.

use nsh_core::prelude::SharedString;

use super::conversation::EntryKind;
use super::settings::ProfileId;
use super::tabs::Kind;
use super::thread::Status;
use super::{Desk, Millis, Model, ProjectId, ThreadId, WindowId};
use crate::agent::StepState;
use crate::plain;

/// A thread as a row, a tab or a cell shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ThreadLine {
    pub(crate) title: SharedString,
    pub(crate) status: Status,
    /// The name of its profile.
    pub(crate) agent: SharedString,
    pub(crate) project: SharedString,
    /// What it does now, or what came of what it did last.
    pub(crate) doing: SharedString,
}

/// The default for a thread that is gone: a row of it is about to go too.
pub(crate) fn line(model: &Model, id: ThreadId) -> ThreadLine {
    let Some(thread) = model.threads.get(&id) else {
        return ThreadLine::default();
    };
    ThreadLine {
        title: thread.title.clone(),
        status: thread.status,
        agent: model
            .profile_of(thread)
            .map(|profile| profile.name.clone())
            .unwrap_or_default(),
        project: model
            .project(thread.desk.project)
            .map(|project| project.name.clone())
            .unwrap_or_default(),
        doing: thread.doing.clone(),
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
        Kind::Thread(id) => model
            .threads
            .get(&id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default(),
        Kind::Settings => "Settings".into(),
        Kind::Agents => "Agents".into(),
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

/// The threads by project, as the sidebar lists them: the projects in
/// their order, the threads of each as they were begun, so that a row
/// stays where it is while its thread works.
pub(crate) fn by_project(model: &Model) -> Vec<(ProjectId, Vec<ThreadId>)> {
    model
        .projects
        .iter()
        .map(|project| {
            let threads = listed(model)
                .filter(|thread| thread.desk.project == project.id)
                .map(|thread| thread.id)
                .collect();
            (project.id, threads)
        })
        .collect()
}

/// The threads that are not archived.
fn listed(model: &Model) -> impl Iterator<Item = &super::Thread> {
    model.threads.values().filter(|thread| !thread.archived)
}

/// The tab in front in a window.
pub(crate) fn focused(model: &Model, window: WindowId) -> Option<Kind> {
    model.windows.get(window).and_then(|of| of.tabs.focus())
}

/// The thread a window is about: the one in front or, behind another kind
/// of tab, the one used last of those open there.
pub(crate) fn current(model: &Model, window: WindowId) -> Option<ThreadId> {
    let here = |&id: &ThreadId| model.windows.window_of(Kind::Thread(id)) == Some(window);
    focused(model, window)
        .and_then(Kind::thread)
        .or_else(|| model.recent.iter().copied().find(here))
}

/// What is typed for the thread.
pub(crate) fn draft(model: &Model, id: ThreadId) -> String {
    model
        .desk(id)
        .map(|desk| desk.draft.text.clone())
        .unwrap_or_default()
}

pub(crate) fn status(model: &Model, id: ThreadId) -> Status {
    let thread = model.threads.get(&id);
    thread.map(|thread| thread.status).unwrap_or_default()
}

/// What answers in a thread: the model, and its effort and permission.
pub(crate) fn runs_on(model: &Model, id: ThreadId) -> (SharedString, SharedString) {
    let Some(Desk { setup, .. }) = model.desk(id) else {
        return Default::default();
    };
    let (effort, permission) = (setup.effort.label(), setup.permission.label());
    let how = format!("{effort} \u{b7} {permission}");
    (setup.model.clone(), how.into())
}

/// Where a thread works: the project, and its branch.
pub(crate) fn works_in(model: &Model, id: ThreadId) -> (SharedString, SharedString) {
    let Some(desk) = model.desk(id) else {
        return Default::default();
    };
    let project = model.project(desk.project);
    (
        project
            .map(|project| project.name.clone())
            .unwrap_or_default(),
        desk.branch.clone(),
    )
}

/// How far the plan of a thread's last turn is: the steps done, of all.
pub(crate) fn plan(model: &Model, id: ThreadId) -> Option<(usize, usize)> {
    model
        .threads
        .get(&id)?
        .conversation
        .iter()
        .rev()
        .map(|(_, entry)| &entry.kind)
        .take_while(|kind| !matches!(kind, EntryKind::User { .. }))
        .find_map(|kind| match kind {
            EntryKind::Plan(steps) => {
                let done = steps.iter().filter(|step| step.state == StepState::Done);
                Some((done.count(), steps.len()))
            }
            _ => None,
        })
}

/// What the user said last.
pub(crate) fn last_said(model: &Model, id: ThreadId) -> SharedString {
    let Some(thread) = model.threads.get(&id) else {
        return SharedString::default();
    };
    thread
        .conversation
        .iter()
        .rev()
        .find_map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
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

pub(crate) fn shows_sidebar(model: &Model, window: WindowId) -> bool {
    let window = model.windows.get(window);
    window.is_some_and(|window| window.sidebar.is_shown())
}

/// How much of the model's context the thread takes, from 0 to 1.
pub(crate) fn context_share(model: &Model, id: ThreadId) -> Option<f32> {
    let thread = model.threads.get(&id)?;
    let context = model.profile_of(thread)?.context;
    Some((thread.context_used as f32 / context as f32).min(1.0))
}

/// The last line a thread's agent wrote ([`plain::last_line`]), for an
/// overview of it. It grows as text streams in: read it with
/// [`crate::store::Store::last_line`], which follows that.
pub(crate) fn last_line(model: &Model, id: ThreadId) -> SharedString {
    let Some(thread) = model.threads.get(&id) else {
        return SharedString::default();
    };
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
