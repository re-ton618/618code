//! What is done to threads: starting one, writing to it, answering what it
//! asks, stopping it, and taking in what the agents report.

use nsh_core::prelude::SharedString;

use super::conversation::EntryKind;
use super::settings::{Profile, ProfileId};
use super::tabs::{Kind, Message as TabMessage};
use super::thread::{Desk, Draft, Setup, Thread};
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach, Status, ThreadId, WindowId};
use super::{chat, select};
use crate::agent::{
    Command, Decision, Effort, Event, Order, Permission, Report, RequestId, TurnOutcome, TurnSetup,
};

/// What a thread that streams for the stress of it is told, over and over.
const STRESS_PROMPT: &str = "Keep going.";

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// A thread is to begin, empty, in a tab of the window: with the
    /// profile and in the project named, or the default one and where the
    /// window's current thread works.
    Started {
        window: WindowId,
        profile: Option<ProfileId>,
        project: Option<ProjectId>,
    },
    DraftChanged(ThreadId, String),
    /// A file is to go with the next message.
    Attached(ThreadId, SharedString),
    /// The file at this place is not.
    Detached(ThreadId, usize),
    /// What is typed goes to the agent: now, as the answer it waits for, or
    /// once its turn ends.
    Sent(ThreadId),
    /// The same, with this in place of what is typed, which stays: a
    /// starting point of an empty thread, or what a turn that failed was
    /// told.
    Prompted(ThreadId, Draft),
    /// The queued message of this number is not to be sent.
    Unqueued(ThreadId, u32),
    Stopped(ThreadId),
    Decided {
        thread: ThreadId,
        request: RequestId,
        decision: Decision,
    },
    Replied {
        thread: ThreadId,
        request: RequestId,
        text: SharedString,
    },
    ProfileChosen(ThreadId, ProfileId),
    ModelChosen(ThreadId, SharedString),
    EffortChosen(ThreadId, Effort),
    PermissionChosen(ThreadId, Permission),
    ProjectChosen(ThreadId, ProjectId),
    BranchChosen(ThreadId, SharedString),
    /// The thread leaves the lists; its tab closes and its turn stops.
    Archived(ThreadId),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let effects = match message {
        Message::Started {
            window,
            profile,
            project,
        } => return model.start(now, window, profile, project).into(),
        Message::DraftChanged(target, text) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.draft.text = text;
            }
            Vec::new()
        }
        Message::Attached(target, name) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.draft.attachments.push(name);
            }
            Vec::new()
        }
        Message::Detached(target, at) => {
            if let Some(desk) = model.desk_mut(target)
                && at < desk.draft.attachments.len()
            {
                desk.draft.attachments.remove(at);
            }
            Vec::new()
        }
        Message::Sent(id) => {
            if !model.can_send(id) {
                return Reach::Nothing.into();
            }
            let Some(desk) = model.desk_mut(id) else {
                return Reach::Nothing.into();
            };
            let draft = std::mem::take(&mut desk.draft);
            model.send(now, id, draft)
        }
        Message::Prompted(id, draft) => model.send(now, id, draft),
        Message::Unqueued(id, number) => {
            if let Some(thread) = model.threads.get_mut(&id) {
                thread.queue.retain(|queued| queued.id != number);
            }
            Vec::new()
        }
        Message::Stopped(id) => model.stop(now, id),
        Message::Decided {
            thread: id,
            request,
            decision,
        } => {
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            if !thread.decided(request, decision) {
                return Reach::Nothing.into();
            }
            vec![order(id, Command::Decide { request, decision })]
        }
        Message::Replied {
            thread: id,
            request,
            text,
        } => {
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            if !thread.replied(request, text.clone()) {
                return Reach::Nothing.into();
            }
            vec![order(id, Command::Reply { request, text })]
        }
        Message::ProfileChosen(target, id) => {
            let setup = model.settings.profile(id).map(Setup::of);
            if let (Some(desk), Some(setup)) = (model.desk_mut(target), setup) {
                desk.setup = setup;
            }
            Vec::new()
        }
        Message::ModelChosen(target, name) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.setup.model = name;
            }
            Vec::new()
        }
        Message::EffortChosen(target, effort) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.setup.effort = effort;
            }
            Vec::new()
        }
        Message::PermissionChosen(target, permission) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.setup.permission = permission;
            }
            Vec::new()
        }
        Message::ProjectChosen(target, id) => {
            let branch = model
                .project(id)
                .and_then(|project| project.branches.first().cloned());
            if let (Some(desk), Some(branch)) = (model.desk_mut(target), branch) {
                desk.project = id;
                desk.branch = branch;
            }
            Vec::new()
        }
        Message::BranchChosen(target, branch) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.branch = branch;
            }
            Vec::new()
        }
        Message::Archived(id) => {
            let mut effects = model.stop(now, id);
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            thread.archived = true;
            model.recent.retain(|&other| other != id);
            effects.extend(model.close_everywhere(Kind::Thread(id)));
            effects
        }
    };
    effects.into()
}

/// Takes in what the agents reported since the last frame.
pub(super) fn reported(model: &mut Model, reports: Vec<Report>) -> Outcome {
    let mut reach = Reach::Nothing;
    let mut effects = Vec::new();
    for Report { thread, at, event } in reports {
        if let Event::UsageChanged(usage) = event {
            match model
                .usage
                .iter_mut()
                .find(|known| known.provider == usage.provider)
            {
                Some(known) => *known = usage,
                None => model.usage.push(usage),
            }
            reach = Reach::Model;
            continue;
        }
        let Some(of) = model.threads.get_mut(&thread) else {
            continue;
        };
        // Late: the turn was stopped.
        if !of.status.in_turn() {
            continue;
        }
        let finished = event == Event::TurnEnded(TurnOutcome::Finished);
        let ended = matches!(event, Event::TurnEnded(_));
        reach = reach.max(of.apply(at, event));
        if finished {
            effects.extend(model.next_turn(at, thread));
        } else if ended {
            of.unqueue_all();
        }
    }
    Outcome { reach, effects }
}

fn order(thread: ThreadId, command: Command) -> Effect {
    Effect::Order(Order { thread, command })
}

impl Model {
    /// An empty thread in a tab of `window`, its composer in the user's
    /// hands.
    pub(super) fn start(
        &mut self,
        now: Millis,
        window: WindowId,
        profile: Option<ProfileId>,
        project: Option<ProjectId>,
    ) -> Vec<Effect> {
        if self.windows.get(window).is_none() {
            return Vec::new();
        }
        let project = project
            .or_else(|| Some(self.desk(select::current(self, window)?)?.project))
            .and_then(|id| self.project(id))
            .unwrap_or(&self.projects[0]);
        let mut desk = Desk::first(&self.settings, project);
        if let Some(profile) = profile.and_then(|id| self.settings.profile(id)) {
            desk.setup = Setup::of(profile);
        }
        let id = ThreadId(self.next_thread);
        self.next_thread += 1;
        self.threads.insert(id, Thread::new(id, desk, now));
        let mut effects = self.show(window, Kind::Thread(id));
        effects.push(Effect::FocusComposer(id));
        effects
    }

    /// Whether what is typed for the thread can be sent. A question is
    /// answered in words: files alone are no answer.
    pub(crate) fn can_send(&self, id: ThreadId) -> bool {
        self.desk(id).is_some_and(|desk| {
            if select::status(self, id) == Status::AwaitsAnswer {
                !desk.draft.text.trim().is_empty()
            } else {
                !desk.draft.is_empty()
            }
        })
    }

    fn send(&mut self, now: Millis, id: ThreadId, draft: Draft) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(thread) = self.threads.get_mut(&id) else {
            return effects;
        };
        // The end of the list is what the user now wants to see.
        thread.view.scroll = chat::Scroll::default();
        match thread.status {
            Status::AwaitsAnswer => {
                // The files stay for the next message.
                thread.desk.draft.attachments.extend(draft.attachments);
                let asked = thread
                    .awaited()
                    .and_then(|entry| thread.conversation.get(entry))
                    .and_then(|entry| match &entry.kind {
                        EntryKind::Question { asked, .. } => Some(asked.request),
                        _ => None,
                    });
                if let Some(request) = asked {
                    let text = SharedString::from(draft.text);
                    thread.replied(request, text.clone());
                    effects.push(order(id, Command::Reply { request, text }));
                }
            }
            Status::Running | Status::AwaitsApproval => thread.enqueue(draft),
            Status::Idle | Status::Done | Status::Failed => {
                effects.extend(self.prompt(now, id, draft));
            }
        }
        effects
    }

    /// Begins a turn of the thread.
    fn prompt(&mut self, now: Millis, id: ThreadId, draft: Draft) -> Option<Effect> {
        let thread = self.threads.get(&id)?;
        let chosen = &thread.desk.setup;
        let setup = TurnSetup {
            folder: self.project(thread.desk.project)?.folder.clone(),
            provider: self.profile_of(thread)?.provider,
            model: chosen.model.clone(),
            effort: chosen.effort,
            permission: chosen.permission,
        };
        let text = SharedString::from(draft.text);
        self.threads
            .get_mut(&id)?
            .prompted(now, text.clone(), draft.attachments);
        Some(order(id, Command::Prompt { text, setup }))
    }

    /// What goes on in the thread as its turn finished: the message that
    /// waited longest or, while every thread is to stream, one more.
    fn next_turn(&mut self, now: Millis, id: ThreadId) -> Option<Effect> {
        let thread = self.threads.get_mut(&id)?;
        if !thread.queue.is_empty() {
            let draft = thread.queue.remove(0).draft;
            return self.prompt(now, id, draft);
        }
        if self.settings.stress && !thread.archived {
            return self.prompt(now, id, stress());
        }
        None
    }

    /// Every thread at rest begins to stream.
    pub(super) fn stream_everywhere(&mut self, now: Millis) -> Vec<Effect> {
        let idle: Vec<ThreadId> = self
            .threads
            .values()
            .filter(|thread| !thread.archived && !thread.status.in_turn())
            .map(|thread| thread.id)
            .collect();
        idle.into_iter()
            .filter_map(|id| self.prompt(now, id, stress()))
            .collect()
    }

    /// Ends the thread's turn at once; what the agent still tells of it is
    /// passed over. What waited to be sent goes back to the composer:
    /// nothing runs after a stop, and nothing typed is lost.
    pub(super) fn stop(&mut self, now: Millis, id: ThreadId) -> Vec<Effect> {
        let Some(thread) = self.threads.get_mut(&id) else {
            return Vec::new();
        };
        if !thread.status.in_turn() {
            return Vec::new();
        }
        thread.apply(now, Event::TurnEnded(TurnOutcome::Stopped));
        thread.unqueue_all();
        vec![order(id, Command::Stop)]
    }

    /// The profile a thread runs with.
    pub(crate) fn profile_of(&self, thread: &Thread) -> Option<&Profile> {
        self.settings.profile(thread.desk.setup.profile)
    }

    /// Closes the tab wherever it is open.
    fn close_everywhere(&mut self, kind: Kind) -> Vec<Effect> {
        match self.windows.window_of(kind) {
            Some(window) => self.arrange(window, TabMessage::Close(kind)),
            None => Vec::new(),
        }
    }
}

fn stress() -> Draft {
    Draft {
        text: STRESS_PROMPT.to_owned(),
        attachments: Vec::new(),
    }
}
