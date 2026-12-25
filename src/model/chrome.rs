//! The state of what is around the chat, and what it shows: the search of
//! each window, the projects folded in the sidebar, the groups of the
//! Agents tab and the page of Settings.

use std::collections::{BTreeMap, BTreeSet};

use nsh_core::prelude::SharedString;

use super::conversation::{EntryId, EntryKind};
use super::pace::{self, Early, Place};
use super::voice::engines::Task;
use super::{Effect, Millis, Model, Outcome, ProjectId, Status, Thread, ThreadId, WindowId};
use super::{catalog, news, search, select, skills};
use crate::agent::{Ability, RequestId, Tool, Usage, UsageWindow};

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
    Subagents,
    Voice,
    Capri,
    Keybinds,
    About,
    Background,
    Notifications,
    Skills,
    Phone,
}

impl Category {
    /// Every page, in the order the column lists them.
    pub(crate) const ALL: [Self; 12] = [
        Self::Appearance,
        Self::Layout,
        Self::Profiles,
        Self::Subagents,
        Self::Skills,
        Self::Voice,
        Self::Capri,
        Self::Keybinds,
        Self::Notifications,
        Self::Phone,
        Self::Background,
        Self::About,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Layout => "Layout",
            Self::Profiles => "Profiles",
            Self::Subagents => "Subagents",
            Self::Voice => "Voice",
            Self::Capri => "Capri",
            Self::Keybinds => "Keybinds",
            Self::About => "About",
            Self::Background => "Background",
            Self::Notifications => "Notifications",
            Self::Skills => "Skills & MCP",
            Self::Phone => "Phone",
        }
    }

    /// Whether there is anything to set on it.
    fn is_there(self, model: &Model) -> bool {
        self != Self::Skills || skills::agent(model).is_some()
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
            return model.search_changed(window).into();
        }
        Message::CategoryPressed(category) => {
            model.chrome.category = category;
            if category == Category::Voice {
                return vec![Task::List.into(), Task::ListMicrophones.into()].into();
            }
            // It may do so since.
            if category == Category::Notifications {
                return vec![Effect::News(news::Order::AskSystem)].into();
            }
        }
        Message::ProjectPressed(project) => {
            if !model.chrome.folded.remove(&project) {
                model.chrome.folded.insert(project);
            }
        }
    }
    Vec::new().into()
}

// Selects.

/// The pages of Settings there are.
pub(crate) fn categories(model: &Model) -> Vec<Category> {
    let all = Category::ALL.into_iter();
    all.filter(|of| of.is_there(model)).collect()
}

/// The one that shows.
pub(crate) fn category(model: &Model) -> Category {
    let chosen = model.chrome.category;
    if chosen.is_there(model) {
        chosen
    } else {
        Category::default()
    }
}

/// What is typed in the search of `window`.
pub(crate) fn search(model: &Model, window: WindowId) -> &str {
    model
        .chrome
        .searches
        .get(&window)
        .map_or("", String::as_str)
}

/// The same as titles are searched for it, while something is.
pub(super) fn query(model: &Model, window: WindowId) -> Option<String> {
    searches(model, window).then(|| search(model, window).to_lowercase())
}

/// Whether something is searched for in `window`.
pub(crate) fn searches(model: &Model, window: WindowId) -> bool {
    !search(model, window).trim().is_empty()
}

/// The threads whose title or project has every word of the window's
/// search, the last used first; none while nothing is searched for.
pub(crate) fn found(model: &Model, window: WindowId) -> Vec<ThreadId> {
    let Some(query) = query(model, window) else {
        return Vec::new();
    };
    model
        .recent
        .iter()
        .copied()
        .filter(|&id| matches(model, id, &query))
        .collect()
}

/// Whether the thread has every word of `query`, which is in lower case.
pub(super) fn matches(model: &Model, id: ThreadId, query: &str) -> bool {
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
/// something is searched for, the ones found, folded away or not: by their
/// titles, or by what was said in them.
pub(crate) fn sections(model: &Model, window: WindowId) -> Vec<Section> {
    let query = query(model, window);
    select::by_project(model)
        .into_iter()
        .filter_map(|(id, mut threads)| {
            let project = model.project(id)?;
            let folded = query.is_none() && model.chrome.folded.contains(&id);
            let mut waiting = 0;
            if let Some(query) = &query {
                threads.retain(|&id| matches(model, id, query) || search::has(model, window, id));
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

/// What the Agents tab lists a thread under. In this order they are there,
/// and in each folder of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Group {
    /// They wait for the user.
    Waiting,
    /// They ended, well or not, and the user has not looked since.
    Ended,
    Running,
    Rest,
}

impl Group {
    pub(crate) const ALL: [Self; 4] = [Self::Waiting, Self::Ended, Self::Running, Self::Rest];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Needs you",
            Self::Running => "Running",
            Self::Ended => "Done",
            Self::Rest => "Idle",
        }
    }

    pub(super) const fn of(status: Status) -> Self {
        match status {
            Status::AwaitsApproval | Status::AwaitsAnswer => Self::Waiting,
            Status::Running => Self::Running,
            Status::Done | Status::Failed { seen: false } => Self::Ended,
            Status::Failed { seen: true } | Status::Idle => Self::Rest,
        }
    }
}

/// The threads of `group`: those in a turn by how long they are, so that a
/// row stays where it is; the rest by when they last did something.
pub(crate) fn group(model: &Model, group: Group) -> Vec<ThreadId> {
    let mut threads: Vec<&Thread> = select::listed(model)
        .filter(|thread| Group::of(thread.status) == group)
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

/// The other threads that want the user to look, from one they look at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Others {
    pub(crate) group: Group,
    pub(crate) count: usize,
    /// The one to go to.
    pub(crate) next: ThreadId,
}

/// Those that wait for the user, and where none does those that ended; but for
/// `this`. The next is the first of them, or the one after `this` where that is
/// one too: going on and on leads through all.
pub(crate) fn others(model: &Model, this: Option<ThreadId>) -> Option<Others> {
    [Group::Waiting, Group::Ended].into_iter().find_map(|of| {
        let threads = group(model, of);
        let at = threads.iter().position(|&id| Some(id) == this);
        let (before, after) = threads.split_at(at.map_or(0, |at| at + 1));
        let mut others = after.iter().chain(before);
        let next = *others.next().filter(|&&id| Some(id) != this)?;
        let count = threads.len() - usize::from(at.is_some());
        Some(Others {
            group: of,
            count,
            next,
        })
    })
}

/// The same `sections` for a list one scrolls through with a finger: what a
/// folder's threads do first, as ever, and then the one used last.
pub(crate) fn used_last_first(model: &Model, mut sections: Vec<Section>) -> Vec<Section> {
    let order: Vec<_> = Group::ALL
        .into_iter()
        .flat_map(|of| group(model, of))
        .collect();
    let at = |id: &ThreadId| order.iter().position(|of| of == id);
    for section in &mut sections {
        section.threads.sort_by_key(at);
    }
    sections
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
        /// What it is, in words.
        wants: &'static str,
        /// What for: a command line or a path, all of it.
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
    let asked = asks_at(model, id)?;
    match &model.threads.get(&id)?.conversation.get(asked)?.kind {
        EntryKind::Approval { asked, .. } => {
            let (wants, what) = wants(&asked.tool);
            Some(Asks::Approval {
                request: asked.request,
                always: asked.always,
                wants,
                what,
                reason: asked.reason.clone(),
            })
        }
        EntryKind::Question { asked, .. } => Some(Asks::Question {
            request: asked.request,
            text: asked.text.clone(),
            choices: asked.choices.clone(),
            many: asked.many,
        }),
        _ => None,
    }
}

/// What an agent wants that asks for `tool`: what kind of thing, and all that
/// says what exactly.
pub(crate) fn wants(tool: &Tool) -> (&'static str, SharedString) {
    let wants = match tool {
        Tool::Command { .. } => "Wants to run a command",
        Tool::Read { .. } => "Wants to read a file",
        Tool::Search { .. } => "Wants to search",
        Tool::Edit(files) if files.len() > 1 => "Wants to edit files",
        Tool::Edit(_) => "Wants to edit a file",
        Tool::Write(_) => "Wants to write a file",
        Tool::Other { .. } => "Wants to use a tool",
        Tool::Brought(_) => "This folder brings code of its own",
    };
    let what = match tool {
        Tool::Other { name, about } if !about.is_empty() => format!("{name}\n{about}").into(),
        Tool::Brought(brought) => brought.files.clone(),
        tool => tool.target(),
    };
    (wants, what)
}

/// The entry of that.
pub(crate) fn asks_at(model: &Model, id: ThreadId) -> Option<EntryId> {
    let thread = model.threads.get(&id)?;
    let waits = thread.status.awaits_user();
    waits.then(|| thread.awaited()).flatten()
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

/// A limit to tell of.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Limit {
    pub(crate) provider: SharedString,
    pub(crate) window: UsageWindow,
    /// How long before it starts over it runs out, where it does.
    pub(crate) early: Option<Early>,
}

/// The limit that matters the most of all there are: one that is nearly used
/// up, then one that runs out before it starts over, and then the one that
/// is used up the most.
pub(crate) fn tightest_limit(model: &Model, now: Millis) -> Option<Limit> {
    tightest(model, now, |_, _| true)
}

/// The one of those that the thread's model counts against; none where its
/// provider tells of none, nor where its agent does not.
pub(crate) fn limit_of(model: &Model, thread: ThreadId, now: Millis) -> Option<Limit> {
    let (own, name) = usage_of(model, thread)?;
    tightest(model, now, |of, window| {
        of.provider == own.provider && counts(window, &name)
    })
}

/// How long before the limit at `place` starts over it runs out at the
/// present pace; none where it does not, and while no thread that counts
/// against it runs.
pub(crate) fn runs_out_early(model: &Model, place: Place, now: Millis) -> Option<Early> {
    let early = model.offers.pace.early(place, now)?;
    let of = model.offers.usage.get(place.0)?;
    let window = of.windows.get(place.1)?;
    let used = |thread: &Thread| {
        let own = usage_of(model, thread.id);
        own.is_some_and(|(own, name)| own.provider == of.provider && counts(window, &name))
    };
    running(model).any(used).then_some(early)
}

/// Whether a thread runs that counts against a limit.
pub(crate) fn uses_limits(model: &Model) -> bool {
    running(model).any(|thread| usage_of(model, thread.id).is_some())
}

/// The threads that run, and the ones they handed work to.
fn running(model: &Model) -> impl Iterator<Item = &Thread> {
    let threads = model.threads.values();
    threads.filter(|thread| thread.status == Status::Running)
}

/// The limits of the provider of the thread's model, and that one's name in
/// lower case; none where its agent tells of no limits: that may have another
/// account with the provider.
fn usage_of(model: &Model, thread: ThreadId) -> Option<(&Usage, String)> {
    let setup = &model.desk(thread)?.setup;
    if !setup.agent.can(Ability::Limits) {
        return None;
    }
    let runs = catalog::offered(model, setup.agent, &setup.model)?;
    let mut usage = model.offers.usage.iter();
    let own = usage.find(|usage| usage.provider == runs.provider)?;
    let name = runs.selector.split_once('/').map_or("", |(_, name)| name);
    Some((own, name.to_lowercase()))
}

/// Whether the model called `name` counts against the limit.
fn counts(window: &UsageWindow, name: &str) -> bool {
    let mut models = window.models.iter();
    window.models.is_empty() || models.any(|model| name.contains(&model.to_lowercase()))
}

fn tightest(
    model: &Model,
    now: Millis,
    counts: impl Fn(&Usage, &UsageWindow) -> bool,
) -> Option<Limit> {
    let runs_out = |of: &Limit| match of.early? {
        Early::By(early) => Some(of.window.resets_at? - early),
        Early::WithinTheHour => Some(now),
    };
    pace::places(&model.offers.usage)
        .filter(|(_, of, window)| counts(of, window))
        .map(|(place, of, window)| Limit {
            provider: of.provider.clone(),
            window: window.clone(),
            early: runs_out_early(model, place, now),
        })
        .max_by(|one, other| {
            let nearly = |of: &Limit| of.window.used >= NEARLY_USED;
            let used = one.window.used.total_cmp(&other.window.used);
            if nearly(one) || nearly(other) {
                return used;
            }
            match (runs_out(one), runs_out(other)) {
                (Some(one), Some(other)) => other.cmp(&one).then(used),
                (one, other) => one.is_some().cmp(&other.is_some()).then(used),
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Event, Report, TurnOutcome};
    use crate::model::tabs::Kind;
    use crate::model::{Message as ModelMessage, threads, update, windows};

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
    fn where_nobody_waits_the_next_is_one_that_ended() {
        let mut model = model();
        let waits = others(&model, None).unwrap();
        assert_eq!(waits.group, Group::Waiting);
        for thread in model.threads.values_mut() {
            if thread.status.awaits_user() {
                thread.status = Status::Idle;
            }
        }
        let ended = group(&model, Group::Ended);
        let first = others(&model, None).unwrap();
        assert_eq!((first.next, first.count), (ended[0], ended.len()));
        // The last of them leads to none but itself.
        for id in &ended[1..] {
            model.threads.get_mut(id).unwrap().status = Status::Idle;
        }
        assert_eq!(others(&model, Some(ended[0])), None);
    }

    #[test]
    fn a_tool_is_allowed_with_what_it_is_given() {
        let tool = Tool::Other {
            name: "mail".into(),
            about: "to: all".into(),
        };
        assert_eq!(wants(&tool).1, "mail\nto: all");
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
    fn a_thread_is_told_the_tightest_limit_its_own_model_counts_against() {
        let mut model = model();
        let thread = ThreadId(1);
        let told = |limit: Option<Limit>| {
            let limit = limit?;
            Some((limit.provider.to_string(), limit.window.used))
        };
        // The test world's threads run on Anthropic's Opus.
        let own = |used| Some(("Anthropic".to_owned(), used));
        assert_eq!(told(limit_of(&model, thread, 0)), own(0.62));
        let all = Some(("OpenAI".to_owned(), 0.87));
        assert_eq!(told(tightest_limit(&model, 0)), all);
        // One for other models is not its, nor one of another provider.
        let sonnets = UsageWindow {
            used: 0.95,
            models: vec!["Sonnet".into()],
            ..model.offers.usage[0].windows[0].clone()
        };
        model.offers.usage[0].windows.push(sonnets);
        for (selector, limit) in [
            ("anthropic/opus", own(0.62)),
            ("anthropic/sonnet", own(0.95)),
            ("google/flash", None),
            ("acme/one", None),
        ] {
            model.desk_mut(thread).unwrap().setup.model = selector.into();
            assert_eq!(told(limit_of(&model, thread, 0)), limit, "{selector}");
        }
    }

    #[test]
    fn a_limit_that_runs_out_is_told_while_a_thread_that_counts_against_it_runs() {
        const HOUR: Millis = 3_600_000;
        let now = 2 * HOUR;
        let window = |lasts: &'static str, used, hours, of: &[&'static str]| UsageWindow {
            label: format!("{lasts} {}", of.join(" ")).into(),
            lasts: lasts.into(),
            models: of.iter().map(|of| (*of).into()).collect(),
            used,
            resets_at: Some(hours * HOUR),
            length: None,
        };
        let told = |windows: Vec<UsageWindow>| {
            let mut model = model();
            let usage = Usage {
                provider: "Anthropic".into(),
                windows,
            };
            let told = catalog::Message::UsageTold(vec![usage]);
            update(&mut model, now, ModelMessage::Offers(told));
            model
        };
        let tells = |model: &Model| {
            let limit = limit_of(model, ThreadId(1), now).unwrap();
            (limit.window.lasts.to_string(), limit.early.is_some())
        };
        let hours = || window("5 hours", 0.5, 5, &[]);
        let week = |used| window("week", used, 10, &[]);

        // It comes before one that lasts though more of that is used.
        let mut model = told(vec![week(0.7), hours()]);
        assert_eq!(tells(&model), ("5 hours".to_owned(), true));
        // Unless that is nearly used up.
        let nearly = told(vec![week(0.9), hours()]);
        assert_eq!(tells(&nearly), ("week".to_owned(), false));

        // One for other models is not this thread's, nor used by it.
        let of_sonnet = window("5 hours", 0.6, 5, &["Sonnet"]);
        let other = told(vec![week(0.2), of_sonnet]);
        assert_eq!(tells(&other), ("week".to_owned(), false));
        let early = |model: &Model| runs_out_early(model, (0, 1), now).is_some();
        assert!(!early(&other));
        let mut other = other;
        other.desk_mut(ThreadId(1)).unwrap().setup.model = "anthropic/sonnet".into();
        assert!(early(&other));

        // Nothing runs any more.
        for id in group(&model, Group::Running) {
            model.threads.get_mut(&id).unwrap().status = Status::Idle;
        }
        assert_eq!(tells(&model), ("week".to_owned(), false));
        assert!(!uses_limits(&model));
    }

    #[test]
    fn a_folder_lists_who_waits_then_the_news_then_who_works_then_the_rest() {
        let mut model = model();
        let harbor = |model: &Model| -> Vec<u32> {
            let threads = sections(model, WindowId::MAIN).remove(0).threads;
            threads.iter().map(|id| id.0).collect()
        };
        // One asks, one failed, one runs and one is at rest.
        assert_eq!(harbor(&model), [4, 7, 1, 8]);
        // Looked at, the one that failed is no news, though it still says
        // that it failed.
        let show = |model: &mut Model, id| {
            let show = windows::Message::Show(WindowId::MAIN, Kind::Thread(ThreadId(id)));
            update(model, 0, ModelMessage::Windows(show));
        };
        show(&mut model, 7);
        assert_eq!(harbor(&model), [4, 1, 7, 8]);
        assert_eq!(
            model.threads[&ThreadId(7)].status,
            Status::Failed { seen: true }
        );

        let end = |model: &mut Model, id| {
            let report = Report {
                thread: ThreadId(id),
                at: 0,
                event: Event::TurnEnded(TurnOutcome::Finished),
            };
            update(model, 0, ModelMessage::Agents(vec![report]));
        };
        // Out of sight it comes up as it finishes; in front of the user it
        // goes to the rest at once.
        let mut looked_at = self::model();
        end(&mut model, 1);
        assert_eq!(harbor(&model), [4, 1, 7, 8]);
        assert!(group(&model, Group::Ended).contains(&ThreadId(1)));
        end(&mut looked_at, 1);
        assert_eq!(harbor(&looked_at), [4, 7, 1, 8]);
        assert!(group(&looked_at, Group::Rest).contains(&ThreadId(1)));
    }
}
