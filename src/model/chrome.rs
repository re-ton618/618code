//! The state of what is around the chat, and what it shows: the search of
//! each window, the projects folded in the sidebar, the groups of the
//! Agents tab and the page of Settings.

use std::collections::{BTreeMap, BTreeSet};

use nsh_core::prelude::SharedString;

use super::conversation::EntryKind;
use super::select;
use super::{Model, Outcome, ProjectId, Status, Thread, ThreadId, WindowId};
use crate::agent::RequestId;

/// From here on a limit is nearly used up.
pub(crate) const NEARLY_USED: f32 = 0.8;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct State {
    /// What is typed in the search of each window's top bar; none is empty.
    searches: BTreeMap<WindowId, String>,
    /// The page the Settings tab shows.
    pub(crate) category: Category,
    /// The projects whose threads the sidebar does not list.
    folded: BTreeSet<ProjectId>,
}

/// A page of the Settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Category {
    #[default]
    Appearance,
    Layout,
    Profiles,
    Keybinds,
    About,
}

impl Category {
    /// Every page, in the order the column lists them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Appearance,
        Self::Layout,
        Self::Profiles,
        Self::Keybinds,
        Self::About,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Layout => "Layout",
            Self::Profiles => "Profiles",
            Self::Keybinds => "Keybinds",
            Self::About => "About",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    SearchChanged(WindowId, String),
    CategoryPressed(Category),
    /// The project's header in the sidebar was pressed: its threads fold
    /// away, or show again.
    ProjectPressed(ProjectId),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::SearchChanged(window, text) => {
            if text.is_empty() {
                model.chrome.searches.remove(&window);
            } else {
                model.chrome.searches.insert(window, text);
            }
        }
        Message::CategoryPressed(category) => model.chrome.category = category,
        Message::ProjectPressed(project) => {
            if !model.chrome.folded.remove(&project) {
                model.chrome.folded.insert(project);
            }
        }
    }
    Vec::new().into()
}

// Selects.

/// What is typed in the search of `window`.
pub(crate) fn search(model: &Model, window: WindowId) -> &str {
    model
        .chrome
        .searches
        .get(&window)
        .map_or("", String::as_str)
}

/// Whether something is searched for in `window`.
pub(crate) fn searches(model: &Model, window: WindowId) -> bool {
    !search(model, window).trim().is_empty()
}

/// The threads whose title or project has every word of the window's
/// search, the last used first; none while nothing is searched for.
pub(crate) fn found(model: &Model, window: WindowId) -> Vec<ThreadId> {
    if !searches(model, window) {
        return Vec::new();
    }
    let query = search(model, window).to_lowercase();
    model
        .recent
        .iter()
        .copied()
        .filter(|&id| matches(model, id, &query))
        .collect()
}

/// Whether the thread has every word of `query`, which is in lower case.
fn matches(model: &Model, id: ThreadId, query: &str) -> bool {
    let Some(thread) = model.threads.get(&id) else {
        return false;
    };
    let project = model
        .project(thread.desk.project)
        .map_or("", |project| project.name.as_str());
    let said = format!("{} {project}", thread.title).to_lowercase();
    query.split_whitespace().all(|word| said.contains(word))
}

/// A project as the sidebar lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Section {
    pub(crate) project: ProjectId,
    pub(crate) name: SharedString,
    /// How many of its threads wait for the user, while it is folded: the
    /// rows say so themselves.
    pub(crate) waiting: usize,
    pub(crate) folded: bool,
    /// The ones to list.
    pub(crate) threads: Vec<ThreadId>,
}

/// The sidebar of `window`: every project with its threads or, while
/// something is searched for, the ones found, folded away or not.
pub(crate) fn sections(model: &Model, window: WindowId) -> Vec<Section> {
    let query = searches(model, window).then(|| search(model, window).to_lowercase());
    select::by_project(model)
        .into_iter()
        .filter_map(|(id, mut threads)| {
            let project = model.project(id)?;
            let folded = query.is_none() && model.chrome.folded.contains(&id);
            let mut waiting = 0;
            if let Some(query) = &query {
                threads.retain(|&id| matches(model, id, query));
                if threads.is_empty() {
                    return None;
                }
            } else if folded {
                let waits = |id: &&ThreadId| model.threads[id].status.awaits_user();
                waiting = threads.iter().filter(waits).count();
                threads.clear();
            }
            Some(Section {
                project: id,
                name: project.name.clone(),
                waiting,
                folded,
                threads,
            })
        })
        .collect()
}

/// What the Agents tab lists a thread under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    /// They wait for the user.
    Waiting,
    Running,
    /// They ended, well or not, and the user has not gone on with them.
    Ended,
    Rest,
}

impl Group {
    pub(crate) const ALL: [Self; 4] = [Self::Waiting, Self::Running, Self::Ended, Self::Rest];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Needs you",
            Self::Running => "Running",
            Self::Ended => "Done",
            Self::Rest => "Idle",
        }
    }

    const fn of(status: Status) -> Self {
        match status {
            Status::AwaitsApproval | Status::AwaitsAnswer => Self::Waiting,
            Status::Running => Self::Running,
            Status::Done | Status::Failed => Self::Ended,
            Status::Idle => Self::Rest,
        }
    }
}

/// The threads of `group`: those in a turn by how long they are, so that a
/// row stays where it is; the rest by when they last did something.
pub(crate) fn group(model: &Model, group: Group) -> Vec<ThreadId> {
    let mut threads: Vec<&Thread> = model
        .threads
        .values()
        .filter(|thread| !thread.archived && Group::of(thread.status) == group)
        .collect();
    match group {
        Group::Waiting => threads.sort_by_key(|thread| (thread.changed_at, thread.id)),
        Group::Running => threads.sort_by_key(|thread| (thread.turn_began, thread.id)),
        Group::Ended | Group::Rest => {
            threads.sort_by_key(|thread| (std::cmp::Reverse(thread.changed_at), thread.id));
        }
    }
    threads.into_iter().map(|thread| thread.id).collect()
}

/// The threads in a turn: `current` first, then those that wait for the
/// user, then the rest, each where it was as the others come and go.
pub(crate) fn at_work(model: &Model, current: Option<ThreadId>) -> Vec<ThreadId> {
    let mut threads = group(model, Group::Waiting);
    threads.extend(group(model, Group::Running));
    threads.sort_by_key(|&id| Some(id) != current);
    threads
}

/// What a thread waits for the user to say.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asks {
    Approval {
        request: RequestId,
        /// It can be allowed for good.
        always: bool,
        /// What for: a command line or a path.
        what: SharedString,
        /// Why, where there is more to say.
        reason: SharedString,
    },
    Question {
        request: RequestId,
        text: SharedString,
        choices: Vec<SharedString>,
        many: bool,
    },
}

pub(crate) fn asks(model: &Model, id: ThreadId) -> Option<Asks> {
    let thread = model.threads.get(&id)?;
    if !thread.status.awaits_user() {
        return None;
    }
    match &thread.conversation.get(thread.awaited()?)?.kind {
        EntryKind::Approval { asked, .. } => Some(Asks::Approval {
            request: asked.request,
            always: asked.always,
            what: asked.tool.target(),
            reason: asked.reason.clone(),
        }),
        EntryKind::Question { asked, .. } => Some(Asks::Question {
            request: asked.request,
            text: asked.text.clone(),
            choices: asked.choices.clone(),
            many: asked.many,
        }),
        _ => None,
    }
}

/// How many lines the thread's edits added and removed, all in all.
pub(crate) fn changes(model: &Model, id: ThreadId) -> (u32, u32) {
    let Some(thread) = model.threads.get(&id) else {
        return (0, 0);
    };
    thread
        .conversation
        .iter()
        .flat_map(|(_, entry)| entry.kind.changed())
        .fold((0, 0), |(added, removed), diff| {
            (added + diff.added, removed + diff.removed)
        })
}

/// The limit that is used up the most, once one nearly is.
pub(crate) fn tightest_limit(model: &Model) -> Option<(SharedString, SharedString, f32)> {
    model
        .offers
        .usage
        .iter()
        .flat_map(|usage| {
            usage
                .windows
                .iter()
                .map(move |window| (&usage.provider, window))
        })
        .filter(|(_, window)| window.used >= NEARLY_USED)
        .max_by(|(_, one), (_, other)| one.used.total_cmp(&other.used))
        .map(|(provider, window)| (provider.clone(), window.label.clone(), window.used))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Message as ModelMessage, threads, update};

    fn model() -> Model {
        crate::testing::world()
    }

    fn send(model: &mut Model, message: Message) {
        update(model, 0, ModelMessage::Chrome(message));
    }

    fn typed(model: &mut Model, text: &str) {
        send(
            model,
            Message::SearchChanged(WindowId::MAIN, text.to_owned()),
        );
    }

    #[test]
    fn a_search_finds_words_of_titles_and_projects_in_any_order() {
        let mut model = model();
        typed(&mut model, "  ");
        assert!(found(&model, WindowId::MAIN).is_empty());
        typed(&mut model, "LOGIN harbor");
        assert_eq!(found(&model, WindowId::MAIN), [ThreadId(1)]);
        typed(&mut model, "login lattice");
        assert!(found(&model, WindowId::MAIN).is_empty());
        assert!(sections(&model, WindowId::MAIN).is_empty());
    }

    #[test]
    fn a_folded_project_counts_who_waits_and_a_search_looks_into_it() {
        let mut model = model();
        let first = sections(&model, WindowId::MAIN).remove(0);
        assert!(first.waiting == 0 && !first.threads.is_empty());
        send(&mut model, Message::ProjectPressed(first.project));
        let folded = sections(&model, WindowId::MAIN).remove(0);
        assert_eq!((folded.folded, folded.waiting), (true, 1));
        assert!(folded.threads.is_empty());

        typed(&mut model, "login");
        let sections = sections(&model, WindowId::MAIN);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].threads, [ThreadId(1)]);
    }

    #[test]
    fn every_thread_is_in_one_group_and_one_that_is_answered_runs() {
        let mut model = model();
        let all: usize = Group::ALL
            .into_iter()
            .map(|of| group(&model, of).len())
            .sum();
        assert_eq!(all, model.threads.len());

        let waits = ThreadId(2);
        assert!(group(&model, Group::Waiting).contains(&waits));
        let Some(Asks::Approval { request, .. }) = asks(&model, waits) else {
            panic!("it asks to run something");
        };
        let decided = threads::Message::Decided {
            thread: waits,
            request,
            decision: crate::agent::Decision::AllowOnce,
        };
        update(&mut model, 0, ModelMessage::Threads(decided));
        assert_eq!(asks(&model, waits), None);
        assert!(group(&model, Group::Running).contains(&waits));
    }

    #[test]
    fn the_threads_at_work_begin_with_the_current_one_and_those_that_wait() {
        let model = model();
        let ids = |current| {
            at_work(&model, current)
                .iter()
                .map(|id| id.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(None), [4, 2, 1, 6, 9]);
        assert_eq!(ids(Some(ThreadId(6))), [6, 4, 2, 1, 9]);
        // One at rest is not among them.
        assert_eq!(ids(Some(ThreadId(8))), [4, 2, 1, 6, 9]);
    }

    #[test]
    fn a_limit_is_told_of_once_it_is_nearly_used_up() {
        let mut model = model();
        let (provider, _, used) = tightest_limit(&model).unwrap();
        assert_eq!((provider, used), ("OpenAI".into(), 0.87));
        for window in model.offers.usage.iter_mut().flat_map(|of| &mut of.windows) {
            window.used = window.used.min(0.5);
        }
        assert_eq!(tightest_limit(&model), None);
    }
}
