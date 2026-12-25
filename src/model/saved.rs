//! The folders and the threads as they are kept for the next run. What was
//! said in a thread is its agent's to keep: here is what names it there.

use nsh_core::prelude::SharedString;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use super::aside::Aside;
use super::last_turn::{self, SavedTurn};
use super::pasted::Paste;
use super::projects::{Project, ProjectId};
use super::settings::ProfileId;
use super::side_questions;
use super::spending::CameTo;
use super::steering::TypedAgain;
use super::thread::{Desk, Draft, Known, Setup, Thread};
use super::{Millis, Model, ThreadId};
use crate::agent::{Agent, Effort, Limits, Permission};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Work {
    projects: Vec<SavedProject>,
    threads: Vec<SavedThread>,
    /// The number of the next thread. None is given twice.
    next_thread: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedProject {
    id: u32,
    folder: String,
    /// What its run button starts.
    #[serde(default)]
    command: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedThread {
    id: u32,
    title: String,
    project: u32,
    profile: u32,
    model: String,
    effort: Effort,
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
    /// A kind that is not known, of a later version, is none.
    #[serde(default, deserialize_with = "known")]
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
    #[serde(default, deserialize_with = "known")]
    limit: Option<CameTo>,
    /// When turns ended because of them, by the system's clock.
    #[serde(default)]
    limited: Vec<i64>,
    /// What it cost as it came to the last.
    #[serde(default)]
    cost: Option<f64>,
}

fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(saved: D) -> Result<Option<T>, D::Error> {
    let saved = serde_json::Value::deserialize(saved)?;
    Ok(serde_json::from_value(saved).unwrap_or_default())
}

impl Work {
    pub(super) fn projects(&self) -> Vec<Project> {
        let projects = self.projects.iter();
        projects
            .map(|of| Project {
                command: of.command.clone().into(),
                ..Project::new(ProjectId(of.id), of.folder.clone())
            })
            .collect()
    }

    pub(super) fn next_thread(&self) -> u32 {
        let sides = self
            .threads
            .iter()
            .filter_map(|of| Some(of.side_questions.as_ref()?.0));
        let last = self
            .threads
            .iter()
            .map(|thread| thread.id)
            .chain(sides)
            .max();
        self.next_thread.max(last.unwrap_or_default() + 1)
    }

    /// The threads, at rest. `epoch` is when the app started, in
    /// milliseconds of the system's clock.
    pub(super) fn threads(&self, epoch: Millis) -> impl Iterator<Item = Thread> {
        self.threads.iter().flat_map(move |saved| {
            let text = |text: &str| SharedString::from(text.to_owned());
            let desk = Desk {
                draft: Draft {
                    text: saved.draft.clone(),
                    files: saved.files.iter().map(|file| text(file)).collect(),
                    pastes: saved
                        .pastes
                        .iter()
                        .map(|(mark, of)| Paste::new(*mark, text(of)))
                        .collect(),
                    recalled: None,
                },
                setup: Setup {
                    profile: ProfileId(saved.profile),
                    agent: saved.agent,
                    model: text(&saved.model),
                    effort: saved.effort,
                    permission: saved.permission,
                    limits: saved.limits,
                },
                project: ProjectId(saved.project),
            };
            let mut thread = Thread::new(ThreadId(saved.id), desk, saved.changed_at - epoch);
            thread.title = text(&saved.title);
            thread.context_used = saved.context_used;
            thread.archived = saved.archived;
            // It may have ended while the app was closed, and a turn that was
            // cut is to be seen.
            let stays = |of: &Aside| !saved.in_turn && !of.is_over(epoch);
            thread.aside = saved.aside.filter(stays);
            thread.aside_at = saved.aside_at.unwrap_or(saved.changed_at) - epoch;
            thread.muted = saved.muted;
            thread.limit = saved.limit;
            thread.cost = saved.cost;
            thread.limited = saved.limited.iter().map(|at| at - epoch).collect();
            let typed = saved.typed.iter();
            thread.typed = typed.map(|(at, of)| (at - epoch, text(of))).collect();
            let typed_again = saved.typed_again.iter();
            thread.typed_again = typed_again.map(|of| of.moved(-epoch)).collect();
            thread.session = saved.session.as_deref().map(text);
            if thread.session.is_some() {
                thread.known = Known::Unread;
                thread.doing = "Idle".into();
            }
            if thread.limit == Some(CameTo::Limit) {
                thread.waits_at_limit();
                thread.seen();
            }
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
        let threads = self.threads.iter();
        let turns =
            threads.filter_map(|saved| Some((ThreadId(saved.id), saved.last_turn.as_ref()?)));
        let removed = self.threads.iter().filter(|saved| saved.turn_removed);
        let removed = removed.map(|saved| ThreadId(saved.id));
        last_turn::State::restored(epoch, turns, removed)
    }
}

impl Model {
    /// What is to be kept, at a time when the app started at `epoch`.
    pub(crate) fn work(&self, epoch: Millis) -> Work {
        let kept = |thread: &&Thread| {
            thread.parent.is_none() && (thread.begun() || !thread.desk.draft.is_empty())
        };
        let threads = self.threads.values().filter(kept).map(|thread| {
            let Desk { setup, project, .. } = &thread.desk;
            let draft = thread.unsent();
            let side_questions = side_questions::of(self, thread.id).map(|id| {
                let typed = self.threads[&id].unsent();
                (id.0, typed.whole().into_owned())
            });
            SavedThread {
                id: thread.id.0,
                title: thread.title.to_string(),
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
                pastes: draft
                    .folded()
                    .into_iter()
                    .map(|paste| (paste.mark, paste.text.to_string()))
                    .collect(),
                last_turn: self.last_turns.saved(thread.id, epoch),
                turn_removed: self.last_turns.is_removed(thread.id),
                agent: setup.agent,
                aside: thread.aside,
                aside_at: Some(thread.aside_at + epoch),
                in_turn: thread.status.in_turn(),
                muted: thread.muted,
                typed_again: thread
                    .on_its_way()
                    .iter()
                    .map(|of| of.moved(epoch))
                    .collect(),
                side_questions,
            }
        });
        Work {
            threads: threads.collect(),
            projects: self
                .projects
                .iter()
                .map(|project| SavedProject {
                    id: project.id.0,
                    folder: project.folder.to_string(),
                    command: project.command.to_string(),
                })
                .collect(),
            next_thread: self.next_thread,
        }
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
        self.threads = threads.collect();
    }
}
