//! The folders and the threads as they are kept for the next run. What was
//! said in a thread is its agent's to keep: here is what names it there.
//!
//! A later version of the app may have written it. A folder or a thread that
//! this one cannot make out is in no list, and is saved again as it was
//! ([`Unread`]): that version finds it where it left it, and its tab too, which
//! says here why there is nothing in it.

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::aim::Aimed;
use super::aside::Aside;
use super::computer::OWN_THREADS;
use super::conversation::Conversation;
use super::last_turn::{self, SavedTurn};
use super::pasted::Paste;
use super::phones;
use super::projects::{Project, ProjectId};
use super::settings::ProfileId;
use super::side_questions;
use super::spending::CameTo;
use super::steering::TypedAgain;
use super::thread::{Desk, Draft, Known, Setup, Thread};
use super::{Effect, Millis, Model, ThreadId};
use crate::agent::{Agent, Effort, Limits, Permission, Trust};
use crate::readable::{self, List, Readable, number};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Work {
    projects: List<SavedProject>,
    threads: List<SavedThread>,
    /// The number of the next thread. None is given twice.
    next_thread: u32,
}

impl Readable for Work {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedProject {
    id: u32,
    folder: String,
    /// What its run button starts.
    #[serde(default)]
    command: String,
    /// What the user said of the code in it.
    #[serde(default)]
    trust: Option<Trust>,
}

impl Readable for SavedProject {
    const NEEDS: &'static [&'static str] = &["id", "folder"];
    const GOES_ON: bool = true;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedThread {
    id: u32,
    title: String,
    project: u32,
    profile: u32,
    model: String,
    #[serde(default)]
    effort: Effort,
    /// The least there is, where it is not known.
    #[serde(default)]
    permission: Permission,
    session: Option<String>,
    /// In milliseconds of the system's clock.
    changed_at: i64,
    #[serde(default)]
    context_used: u32,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    draft: String,
    #[serde(default)]
    files: Vec<String>,
    /// The messages that went to the model in other words, each with when,
    /// in milliseconds of the system's clock.
    #[serde(default)]
    typed: Vec<(i64, String)>,
    /// The pastes that are folded in the draft, each with its mark.
    #[serde(default)]
    pastes: Vec<(char, String)>,
    /// What was noted of its last turn.
    #[serde(default)]
    last_turn: Option<SavedTurn>,
    /// That went as the thread was archived.
    #[serde(default)]
    turn_removed: bool,
    /// The one that has the conversation.
    #[serde(default)]
    agent: Agent,
    #[serde(default)]
    aside: Option<Aside>,
    /// When it was put out of the way or archived, by the system's clock;
    /// none in saves of before that was kept.
    #[serde(default)]
    aside_at: Option<i64>,
    /// A turn went on: if that is still so in the next run, the end of the
    /// app cut it.
    #[serde(default)]
    in_turn: bool,
    #[serde(default)]
    muted: bool,
    /// What of the draft was on its way into that turn, by the system's
    /// clock: the agent may have it.
    #[serde(default)]
    typed_again: Vec<TypedAgain>,
    /// The number of the questions about it, and what is typed there.
    #[serde(default)]
    side_questions: Option<(u32, String)>,
    #[serde(default)]
    limits: Limits,
    /// What it was told to have come to of them.
    #[serde(default)]
    limit: Option<CameTo>,
    /// When turns ended because of them, by the system's clock.
    #[serde(default)]
    limited: Vec<i64>,
    /// What it cost as it came to the last.
    #[serde(default)]
    cost: Option<f64>,
    /// The messages that came through Capri, as `typed`.
    #[serde(default)]
    passed_on: Vec<(i64, String)>,
    /// Its title was written for it.
    #[serde(default)]
    title_written: bool,
    #[serde(default)]
    titles_asked: u8,
}

impl SavedThread {
    fn of(model: &Model, thread: &Thread, epoch: Millis) -> Self {
        let Desk { setup, project, .. } = &thread.desk;
        // On a phone, what was sent is kept apart until the computer has it.
        let draft = match model.computer {
            Some(_) => thread.desk.draft.clone(),
            None => thread.unsent(),
        };
        let side_questions = side_questions::of(model, thread.id).map(|id| {
            let typed = model.threads[&id].unsent();
            (id.0, typed.whole().into_owned())
        });
        Self {
            id: thread.id.0,
            title: thread.title.to_string(),
            title_written: thread.title_written,
            titles_asked: thread.titles_asked,
            project: project.0,
            profile: setup.profile.0,
            model: setup.model.to_string(),
            effort: setup.effort,
            permission: setup.permission,
            limits: setup.limits,
            limit: thread.limit,
            cost: thread.cost,
            limited: thread.limited.iter().map(|at| at + epoch).collect(),
            session: thread.session.as_ref().map(ToString::to_string),
            changed_at: thread.changed_at + epoch,
            context_used: thread.context_used,
            archived: thread.archived,
            draft: draft.text.clone(),
            files: draft.files.iter().map(ToString::to_string).collect(),
            typed: thread
                .typed
                .iter()
                .map(|(at, text)| (at + epoch, text.to_string()))
                .collect(),
            pastes: draft.kept_pastes(),
            last_turn: model.last_turns.saved(thread.id, epoch),
            turn_removed: model.last_turns.is_removed(thread.id),
            agent: setup.agent,
            aside: thread.aside,
            aside_at: Some(thread.aside_at + epoch),
            in_turn: thread.status.in_turn() && !thread.is_kept_by_folder(),
            muted: thread.muted,
            typed_again: thread
                .on_its_way()
                .iter()
                .map(|of| of.moved(epoch))
                .collect(),
            side_questions,
            passed_on: thread
                .all_passed_on()
                .map(|(at, text)| (at + epoch, text.to_string()))
                .collect(),
        }
    }

    fn thread(&self, epoch: Millis) -> Thread {
        let text = |text: &str| SharedString::from(text.to_owned());
        let desk = Desk {
            draft: Draft {
                text: self.draft.clone(),
                files: self.files.iter().map(|file| text(file)).collect(),
                pastes: self
                    .pastes
                    .iter()
                    .map(|(mark, of)| Paste::new(*mark, text(of)))
                    .collect(),
                recalled: None,
                through_capri: false,
                from_phone: false,
                // No question is open after a restart.
                aim: Aimed::default(),
            },
            setup: Setup {
                profile: ProfileId(self.profile),
                agent: self.agent,
                model: text(&self.model),
                effort: self.effort,
                permission: self.permission,
                limits: self.limits,
            },
            project: ProjectId(self.project),
        };
        let mut thread = Thread::new(ThreadId(self.id), desk, self.changed_at - epoch);
        thread.title = text(&self.title);
        thread.title_written = self.title_written;
        thread.titles_asked = self.titles_asked;
        thread.context_used = self.context_used;
        thread.archived = self.archived;
        // It may have ended while the app was closed, and a turn that was
        // cut is to be seen.
        let stays = |of: &Aside| !self.in_turn && !of.is_over(epoch);
        thread.aside = self.aside.filter(stays);
        thread.aside_at = self.aside_at.unwrap_or(self.changed_at) - epoch;
        thread.muted = self.muted;
        thread.limit = self.limit;
        thread.cost = self.cost;
        thread.limited = self.limited.iter().map(|at| at - epoch).collect();
        let typed = self.typed.iter();
        thread.typed = typed.map(|(at, of)| (at - epoch, text(of))).collect();
        let passed_on = self.passed_on.iter();
        thread.passed_on = passed_on.map(|(at, of)| (at - epoch, text(of))).collect();
        thread.session = self.session.as_deref().map(text);
        if thread.session.is_some() {
            // Without one the agent has nothing to look for it in.
            let typed_again = self.typed_again.iter();
            thread.typed_again = typed_again.map(|of| of.moved(-epoch)).collect();
            thread.known = Known::Unread;
            thread.doing = "Idle".into();
        }
        if thread.limit == Some(CameTo::Limit) {
            thread.waits_at_limit();
            thread.seen();
        }
        thread
    }
}

impl Readable for SavedThread {
    /// With another agent or no session it would be another thread, and
    /// without its limits it could cost what it may not.
    const NEEDS: &'static [&'static str] = &[
        "id",
        "title",
        "project",
        "profile",
        "model",
        "session",
        "changed_at",
        "agent",
        "limits",
    ];
    const GOES_ON: bool = true;
}

/// What was kept and cannot be made out here, as it was written.
#[derive(Debug, Clone, Default)]
pub(crate) struct Unread {
    projects: readable::Unread,
    threads: readable::Unread,
}

impl Unread {
    /// The folders that have a thread among them.
    pub(super) fn in_projects(&self) -> impl Iterator<Item = ProjectId> {
        let threads = self.threads();
        threads.filter_map(|of| number(of, "project").map(ProjectId))
    }

    /// The numbers of those folders that are among them.
    pub(super) fn projects(&self) -> impl Iterator<Item = ProjectId> {
        let projects = self.projects.iter();
        projects.filter_map(|(_, of)| number(of, "id").map(ProjectId))
    }

    /// Where their last turns were noted.
    pub(super) fn places(&self) -> impl Iterator<Item = &str> {
        let threads = self.threads();
        threads.filter_map(|of| of["last_turn"]["place"].as_str())
    }

    /// The title of the thread of this number among them, or of the one that the
    /// questions of this number are about.
    pub(crate) fn title(&self, id: ThreadId) -> Option<&str> {
        let is = |of: &&Value| [number(of, "id"), side_of(of)].contains(&Some(id.0));
        let title = self.threads().find(is).map(|of| of["title"].as_str());
        title.map(Option::unwrap_or_default)
    }

    fn threads(&self) -> impl Iterator<Item = &Value> {
        self.threads.iter().map(|(_, of)| of)
    }
}

/// The number of the questions about a thread that was passed over.
fn side_of(thread: &Value) -> Option<u32> {
    let side = thread["side_questions"][0].as_u64()?;
    side.try_into().ok()
}

/// A text of the user's that is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    /// It may be another with the next key.
    Typed,
    /// A paste or what was sent.
    Still,
}

impl Work {
    pub(super) fn unread(&self) -> Unread {
        Unread {
            projects: self.projects.unread.clone(),
            threads: self.threads.unread.clone(),
        }
    }

    /// Changes each text of the user's that `other` has another for: they may
    /// be of any length.
    pub(crate) fn change_texts(&mut self, mut other: impl FnMut(Text, &str) -> Option<String>) {
        for thread in &mut self.threads.read {
            let pastes = thread.pastes.iter_mut().map(|(_, text)| text);
            let typed = thread.typed.iter_mut().map(|(_, text)| text);
            let again = thread.typed_again.iter_mut().flat_map(TypedAgain::texts);
            let side = thread.side_questions.iter_mut().map(|(_, text)| text);
            let still = pastes.chain(typed).chain(again);
            let still = still.map(|text| (Text::Still, text));
            let typed = [&mut thread.draft].into_iter().chain(side);
            for (kind, text) in still.chain(typed.map(|text| (Text::Typed, text))) {
                if let Some(other) = other(kind, text) {
                    *text = other;
                }
            }
        }
    }

    pub(super) fn projects(&self) -> Vec<Project> {
        let projects = self.projects.read.iter();
        projects
            .map(|of| Project {
                command: of.command.clone().into(),
                trust: of.trust.clone(),
                ..Project::new(ProjectId(of.id), of.folder.clone())
            })
            .collect()
    }

    pub(super) fn next_thread(&self) -> u32 {
        let threads = self.threads.read.iter();
        let own = threads.flat_map(|of| [Some(of.id), of.side_questions.as_ref().map(|of| of.0)]);
        let others = self.threads.unread.iter();
        let others = others.flat_map(|(_, of)| [number(of, "id"), side_of(of)]);
        let last = own.chain(others).flatten().max();
        self.next_thread.max(last.unwrap_or_default() + 1)
    }

    /// The threads, at rest. `epoch` is when the app started, in
    /// milliseconds of the system's clock.
    pub(super) fn threads(&self, epoch: Millis) -> impl Iterator<Item = Thread> {
        self.threads.read.iter().flat_map(move |saved| {
            let thread = saved.thread(epoch);
            let side = saved.side_questions.as_ref().map(|(number, typed)| {
                let mut side = Thread::side_questions(ThreadId(*number), &thread);
                side.desk.draft.text.clone_from(typed);
                side
            });
            [thread].into_iter().chain(side)
        })
    }

    /// What was noted of their last turns.
    pub(super) fn last_turns(&self, epoch: Millis) -> last_turn::State {
        let threads = self.threads.read.iter();
        let turns =
            threads.filter_map(|saved| Some((ThreadId(saved.id), saved.last_turn.as_ref()?)));
        let removed = self.threads.read.iter().filter(|saved| saved.turn_removed);
        let removed = removed.map(|saved| ThreadId(saved.id));
        last_turn::State::restored(epoch, turns, removed)
    }
}

impl Model {
    /// What is to be kept, at a time when the app started at `epoch`.
    pub(crate) fn work(&self, epoch: Millis) -> Work {
        let kept = |thread: &&Thread| {
            let is_kept = match self.computer {
                // What was said there is told again.
                Some(_) => thread.id.0 >= OWN_THREADS && thread.begun(),
                None => thread.begun() || !thread.unsent().is_empty(),
            };
            thread.parent.is_none() && (is_kept || !thread.desk.draft.is_empty())
        };
        let threads = self.threads.values().filter(kept);
        let threads = threads.map(|thread| SavedThread::of(self, thread, epoch));
        let projects = self.projects.iter().map(|project| SavedProject {
            id: project.id.0,
            folder: project.folder.to_string(),
            command: project.command.to_string(),
            trust: project.trust.clone(),
        });
        let unread = self.unread.clone();
        Work {
            threads: List {
                read: threads.collect(),
                unread: unread.threads,
            },
            projects: List {
                read: projects.collect(),
                unread: unread.projects,
            },
            next_thread: self.next_thread,
        }
    }

    /// Another program went on with the conversation of the thread, which is as
    /// one now that this run did not look at yet: what a start of the app makes
    /// of what is kept of it. It is read as that is, and its agent begins.
    pub(super) fn begin_anew(&mut self, now: Millis, id: ThreadId) -> Vec<Effect> {
        let Some(mut thread) = self.threads.remove(&id) else {
            return Vec::new();
        };
        // It is still sent, and not typed again. Nor is what a turn failed with, if
        // the user sent that again.
        let queue = std::mem::take(&mut thread.queue);
        let returned = std::mem::take(&mut thread.returned);
        let is_sent = |of: &Draft| {
            let files: Vec<_> = of.files.iter().map(ToString::to_string).collect();
            queue.iter().map(|sent| &sent.draft).any(|sent| {
                of.files.iter().all(|file| sent.files.contains(file))
                    && sent.clone().take_out(&of.message(), &files)
            })
        };
        thread.not_taken.take_if(|of| is_sent(of));
        thread.began_with.take_if(|(_, of)| is_sent(of));
        let mut next = Thread {
            queue,
            returned,
            next_queued: thread.next_queued,
            conversation: Conversation::after(&thread.conversation),
            begins: thread.begins,
            of_folder: thread.of_folder.clone(),
            ..SavedThread::of(self, &thread, 0).thread(0)
        };
        // Its agent may run already, for something else.
        next.still_runs_with(thread.runs_with);
        self.threads.insert(id, next);
        self.last_turns.count_anew(id);
        for finishes in self.capri.finishes() {
            finishes.retain(|(of, _)| *of != id);
        }
        let closed = self.news.forget(id);
        let over = phones::tell(self, id, None);
        let read = self.read(id);
        let readies = self.readies(now, id);
        let closed = closed.into_iter().chain(over);
        closed.chain(read).chain(readies).collect()
    }
}

#[cfg(test)]
impl Model {
    /// All there is of the thread, each part by its name.
    pub(crate) fn whole(&self, id: ThreadId) -> Vec<(&'static str, String)> {
        let mut whole = self.threads[&id].whole();
        whole.push(("news", self.news.whole(id)));
        whole.push(("last turn", self.last_turns.whole(id)));
        whole
    }
}

#[cfg(test)]
impl Work {
    /// Threads with these numbers, for the tests' own to take their places.
    pub(crate) fn stand_in(&mut self, ids: std::ops::RangeInclusive<u32>) {
        let threads = ids.map(|id| {
            serde_json::from_value(serde_json::json!({
                "id": id, "title": "", "project": 0, "profile": 0, "model": "",
                "effort": "medium", "permission": "ask", "session": null, "changed_at": 0,
            }))
            .unwrap()
        });
        self.threads = threads.collect::<Vec<_>>().into();
    }
}
