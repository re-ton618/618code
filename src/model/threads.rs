//! What is done to threads: starting one, writing to it, answering what it
//! asks, stopping it, and taking in what the agents report.

use nsh_core::prelude::SharedString;

use super::aim::{Aim, Aimed};
use super::computer::does::{Goes, goes};
use super::projects::Purpose;
use super::settings::{Profile, ProfileId, RunningSubagents};
use super::spending::CameTo;
use super::steering::Way;
use super::subagents::{self, Busy};
use super::tabs::{Kind, Message as TabMessage};
use super::thread::{Abreast, Desk, Draft, Known, Setup, Thread};
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach, ThreadId, WindowId};
use super::{aside, catalog, chat, commands, select};
use crate::agent::{
    Ability, Agent, Command, Decision, Effort, Event, Limits, News, Order, Permission, Report,
    RequestId, SideOrder, SubagentOrder, TurnOutcome, TurnSetup,
};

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
    /// Its tab shows: what was said in it is to be there.
    Shown(ThreadId),
    /// One is to begin with this agent in the project, by its first profile or,
    /// where it has none, with the model it begins with by itself.
    StartedWith {
        window: WindowId,
        agent: Agent,
        project: ProjectId,
    },
    /// The agent is to be asked once more for what it could not tell.
    ReadAgain(ThreadId),
    DraftChanged(ThreadId, String),
    /// These files are to go with the next message.
    Attached(ThreadId, Vec<SharedString>),
    /// The file at this place is not.
    Detached(ThreadId, usize),
    /// What is typed goes to the agent: now, as the answer it waits for, or
    /// into the turn that runs or after it, as Settings has it. A command of
    /// the app's own is carried out.
    Sent(ThreadId),
    /// The same, but the other way where a turn runs ([`super::steering`]).
    SentOther(ThreadId),
    /// The same, with this in place of what is typed, which stays: a
    /// starting point of an empty thread, or what a turn that failed was
    /// told.
    Prompted(ThreadId, Draft),
    /// The queued message of this number is not to be sent.
    Unqueued(ThreadId, u32),
    /// It is to go into the turn that runs.
    QueuedSteered(ThreadId, u32),
    /// The message of this number, which is on its way into the turn, is not
    /// to be sent after all.
    TakenBack(ThreadId, u32),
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
    /// Another agent is to have the thread, with this model of its.
    AgentChosen(ThreadId, Agent, SharedString),
    EffortChosen(ThreadId, Effort),
    PermissionChosen(ThreadId, Permission),
    /// What the thread may cost from now on.
    LimitsChosen(ThreadId, Limits),
    /// The user read what was told of what it cost.
    LimitPutAway(ThreadId),
    /// The questions about the thread are to show, for one more.
    AskOnSide(ThreadId),
    /// What waits to be sent may go out now.
    GoOn(ThreadId),
    /// Only one nothing was said in can go elsewhere.
    ProjectChosen(ThreadId, ProjectId),
    /// The thread leaves the lists; its tab closes and its turn stops.
    Archived(ThreadId),
    /// The user is not to be told of it, or is again.
    Muted(ThreadId, bool),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let goes = goes(model, now, &message);
    if matches!(goes, Goes::Nowhere) {
        return vec![Effect::SaveWork].into();
    }
    let outcome = change(model, now, message);
    model.went(now, goes, outcome.reach);
    outcome
}

fn change(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let effects = match message {
        Message::Started {
            window,
            profile,
            project,
        } => return model.start(now, window, profile, project).into(),
        Message::StartedWith {
            window,
            agent,
            project,
        } => return model.start_with(now, window, agent, project).into(),
        Message::Shown(id) => {
            let unread = |thread: &Thread| thread.known == Known::Unread;
            if !model.threads.get(&id).is_some_and(unread) {
                return Reach::Nothing.into();
            }
            let reads = model.read(id);
            let thread = &model.threads[&id];
            // What was typed before may be sent as it is, and a model that is not
            // known only the agent can tell.
            let needs_agent = !thread.desk.draft.is_empty() || thread.desk.setup.model.is_empty();
            let readies = needs_agent.then(|| model.make_ready(now, id)).flatten();
            reads.into_iter().chain(readies).collect()
        }
        Message::ReadAgain(id) => model.read(id).into_iter().collect(),
        Message::DraftChanged(target, text) => {
            if let Some((was, recalled)) = model.type_in(now, target, text) {
                // A command that comes back is no reason to open the menu,
                // which would keep the arrows.
                if !recalled {
                    model.hints.typed(target, was);
                }
                let thread = model.threads.get_mut(&target);
                if let Some(parent) = thread.and_then(|of| of.parent.as_mut()) {
                    parent.refused = None;
                }
            }
            let mut effects = vec![Effect::SaveWork];
            // Before the menu, which has what can be typed after a slash of it.
            if model.desk(target).is_some_and(|of| !of.draft.is_empty()) {
                effects.extend(model.make_ready(now, target));
            }
            effects.extend(model.draft_changed(now, target));
            effects
        }
        Message::Attached(target, files) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.draft.files.extend(files);
            }
            let readies = model.make_ready(now, target);
            readies.into_iter().chain([Effect::SaveWork]).collect()
        }
        Message::Detached(target, at) => {
            if let Some(desk) = model.desk_mut(target)
                && at < desk.draft.files.len()
            {
                desk.draft.files.remove(at);
            }
            vec![Effect::SaveWork]
        }
        Message::Sent(id) => return model.sent(now, id, Way::Set),
        Message::SentOther(id) => return model.sent(now, id, Way::Other),
        Message::Prompted(id, draft) => model.send(now, id, draft, Way::Set, Aim::Message),
        Message::Unqueued(id, number) => {
            if let Some(thread) = model.threads.get_mut(&id) {
                thread.queue.retain(|queued| queued.id != number);
            }
            vec![Effect::SaveWork]
        }
        Message::QueuedSteered(id, number) => {
            let mut effects = model.steer_queued(now, id, number);
            effects.push(Effect::SaveWork);
            effects
        }
        Message::TakenBack(id, number) => {
            let mut effects = model.take_back(id, number);
            effects.push(Effect::SaveWork);
            effects
        }
        Message::Stopped(id) => model.stop(now, id),
        Message::Decided {
            thread: id,
            request,
            decision,
        } => {
            if request == RequestId::FOLDER {
                return model.trust(id, decision != Decision::Deny).into();
            }
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            if !thread.decided(request, decision) {
                return Reach::Nothing.into();
            }
            thread.allowed_always |= decision == Decision::AllowAlways;
            let mut effects = vec![order(id, Command::Decide { request, decision })];
            effects.extend(thread.hears(aside::News::Said));
            effects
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
            let mut effects = vec![order(id, Command::Reply { request, text })];
            effects.extend(thread.hears(aside::News::Said));
            effects
        }
        Message::ProfileChosen(target, id) => {
            let Some(setup) = model.settings.profile(id).map(Setup::of) else {
                return Reach::Nothing.into();
            };
            return model.set_up(now, target, setup);
        }
        Message::AgentChosen(target, agent, selector) => {
            let Some(setup) = model.desk(target).map(|desk| &desk.setup) else {
                return Reach::Nothing.into();
            };
            let setup = model.given_to(setup, agent, selector, setup.effort);
            return model.set_up(now, target, setup);
        }
        Message::ModelChosen(target, selector) => {
            if let Some(Setup { agent, effort, .. }) = model.desk(target).map(|desk| &desk.setup) {
                let effort = catalog::effort_for(model, *agent, &selector, *effort);
                if let Some(desk) = model.desk_mut(target) {
                    desk.setup.model = selector;
                    desk.setup.effort = effort;
                }
            }
            vec![Effect::SaveWork]
        }
        Message::EffortChosen(target, effort) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.setup.effort = effort;
            }
            vec![Effect::SaveWork]
        }
        Message::PermissionChosen(target, permission) => {
            if let Some(desk) = model.desk_mut(target) {
                desk.setup.permission = permission;
            }
            let next = model.go_on(now, target);
            let binds = model.permit(target);
            next.into_iter()
                .chain(binds)
                .chain([Effect::SaveWork])
                .collect()
        }
        Message::AskOnSide(id) => model.ask_on_side(now, id, Draft::default()),
        Message::LimitsChosen(id, limits) => model.limit(now, id, limits),
        Message::LimitPutAway(id) => model.put_limit_away(id),
        Message::GoOn(id) => match model.go_on(now, id) {
            Some(effect) => vec![effect, Effect::SaveWork],
            None => return Reach::Nothing.into(),
        },
        Message::ProjectChosen(target, id) => {
            model.work_in(target, id);
            vec![Effect::SaveWork]
        }
        Message::Archived(id) => {
            let mut effects = model.stop(now, id);
            // Nobody waits for what was on its way.
            effects.extend(model.stop(now, id));
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            // What waits for its subagents, which go too, would never be sent.
            thread.unqueue_all();
            thread.archived = true;
            thread.readied = None;
            thread.aside = None;
            thread.aside_at = now;
            model.recent.retain(|&other| other != id);
            effects.extend(model.close_everywhere(Kind::Thread(id)));
            effects.extend(model.drop_subagents(id));
            effects.push(order(id, Command::Leave));
            effects.push(Effect::SaveWork);
            effects
        }
        Message::Muted(id, muted) => {
            let Some(thread) = model.threads.get_mut(&id) else {
                return Reach::Nothing.into();
            };
            thread.muted = muted;
            vec![Effect::SaveWork]
        }
    };
    effects.into()
}

/// Takes in what the agents reported since the last frame.
pub(super) fn reported(model: &mut Model, reports: Vec<Report>) -> Outcome {
    let mut reach = Reach::Nothing;
    let mut effects = Vec::new();
    for Report { thread, at, event } in reports {
        let Some(of) = model.threads.get_mut(&thread) else {
            continue;
        };
        match event {
            Event::SessionNamed(session) => {
                // Each process says it once, as it begins.
                of.allowed_always = false;
                if of.session.as_ref() != Some(&session) {
                    of.session = Some(session);
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::Titled(title) => {
                if of.take_title(&title) {
                    reach = Reach::Model;
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::ModelNamed(selector) => {
                if let Some((runs_on, _)) = of.runs_on.as_mut().filter(|(of, _)| of.is_empty()) {
                    runs_on.clone_from(&selector);
                }
                if of.desk.setup.model.is_empty() {
                    of.desk.setup.model = selector;
                    reach = Reach::Model;
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::Brings(asked) => {
                effects.extend(model.asks_of_folder(at, thread, asked));
                reach = Reach::Model;
                continue;
            }
            Event::Slashes(slashes) => {
                of.begins = false;
                let (project, agent) = (of.desk.project, of.desk.setup.agent);
                if model.commands.know(project, agent, slashes) {
                    reach = Reach::Model;
                }
                effects.extend(model.enter_again(at, project, agent));
                continue;
            }
            Event::RunsWith(runs_with) => {
                of.still_runs_with(runs_with);
                if runs_with.is_none() {
                    of.readied = None;
                }
                reach = Reach::Model;
                if let Some(effect) = model.go_on(at, thread) {
                    effects.extend([effect, Effect::SaveWork]);
                }
                continue;
            }
            Event::Remembered(past) => {
                if of.known == Known::Reading {
                    of.remember(past);
                    of.abreast = Abreast::Yes;
                    reach = Reach::Model;
                    // What was typed meanwhile, and what the agent has.
                    effects.extend(model.go_on(at, thread));
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::Changed => {
                effects.extend(model.begin_anew(at, thread));
                reach = Reach::Model;
                continue;
            }
            Event::Abreast => {
                of.abreast = Abreast::Yes;
                if let Some(effect) = model.go_on(at, thread) {
                    reach = Reach::Model;
                    effects.extend([effect, Effect::SaveWork]);
                }
                continue;
            }
            Event::Rests => {
                effects.extend(model.rests(thread));
                continue;
            }
            // Of a limit that is not so any more it is no news.
            Event::LimitNear => {
                if !of.limits_moved() {
                    of.came_to(CameTo::Warning);
                    reach = Reach::Model;
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::LimitReached { spent } => {
                effects.extend(of.limit_reached(at, spent));
                reach = Reach::Model;
                effects.push(Effect::SaveWork);
                // One that was refused may go out by now.
                effects.extend(model.go_on(at, thread));
                continue;
            }
            Event::Woke => {
                if !of.status.in_turn() {
                    of.woke(at);
                    effects.extend(of.hears(aside::News::Goes));
                    reach = Reach::Model;
                }
                continue;
            }
            // Of these it is told after the end of a turn too.
            Event::Steered(message) => {
                if of.steered(at, message) {
                    reach = Reach::Model;
                    effects.push(Effect::SaveWork);
                }
                continue;
            }
            Event::NotSteered(message) => {
                of.not_steered(message);
                of.stopped();
                reach = Reach::Model;
                effects.push(Effect::SaveWork);
                effects.extend(model.go_on(at, thread));
                continue;
            }
            Event::ContextTold(told) => {
                of.context_told(told);
                reach = Reach::Model;
                continue;
            }
            Event::Side(event) => {
                // It is the limit of the thread.
                if let Event::LimitReached { spent } = *event {
                    effects.extend(of.may_cost_no_more(spent));
                    reach = Reach::Model;
                    effects.push(Effect::SaveWork);
                    continue;
                }
                let ended = matches!(*event, Event::TurnEnded(_));
                let (told, effect) = model.side_told(at, thread, *event);
                // One that went out is not typed any more.
                if ended || effect.is_some() {
                    effects.push(Effect::SaveWork);
                }
                reach = reach.max(told).max(if effect.is_some() {
                    Reach::Model
                } else {
                    Reach::Nothing
                });
                effects.extend(effect);
                continue;
            }
            // They may work on while the thread's own agent rests.
            Event::Subagent { name, news } => {
                if news == News::Used {
                    let project = of.desk.project;
                    effects.extend(model.look_at(project));
                }
                reach = reach.max(model.subagent_told(at, thread, name, news));
                // It may have been the last one that was waited for.
                if let Some(effect) = model.go_on(at, thread) {
                    effects.extend([effect, Effect::SaveWork]);
                    reach = Reach::Model;
                }
                continue;
            }
            // Late: the turn was stopped.
            _ if !of.status.in_turn() => continue,
            event => {
                let finished = event == Event::TurnEnded(TurnOutcome::Finished);
                let ended = matches!(event, Event::TurnEnded(_));
                if matches!(event, Event::Reworded { .. }) {
                    effects.push(Effect::SaveWork);
                }
                let project = of.desk.project;
                let changes =
                    matches!(event, Event::ToolEnded { call, .. } if of.changes_files(call));
                let answers = matches!(
                    event,
                    Event::ThinkingChunk(_)
                        | Event::TextChunk(_)
                        | Event::ToolStarted { .. }
                        | Event::ApprovalAsked(_)
                        | Event::QuestionAsked(_)
                );
                if answers && model.settings.titles && of.wants_title() {
                    effects.push(Effect::SaveWork);
                    effects.push(if of.desk.setup.agent.can(Ability::Titles) {
                        order(thread, Command::Title)
                    } else {
                        Effect::WriteTitle(thread)
                    });
                }
                let news = aside::News::of(&event);
                reach = reach.max(of.may_ask(at, |of| of.apply(at, event)));
                effects.extend(news.and_then(|news| of.hears(news)));
                if ended {
                    effects.extend([Effect::SaveWork, Effect::ReadBranches]);
                    if of.desk.setup.agent.can(Ability::Limits) {
                        effects.push(Effect::AskUsage);
                    }
                }
                // What was sent after a stop goes on after it.
                let stopped = ended && of.stopped();
                let outgrew = ended && std::mem::take(&mut of.outgrew);
                if finished || stopped || outgrew {
                    effects.extend(model.go_on(at, thread));
                } else if ended && !of.stopping && of.limit != Some(CameTo::Limit) {
                    // At its limit they wait until it may cost more.
                    of.unqueue_all();
                }
                if changes {
                    effects.extend(model.look_at(project));
                }
            }
        }
    }
    Outcome { reach, effects }
}

pub(super) fn order(thread: ThreadId, command: Command) -> Effect {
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
        let of = |thread: &ThreadId| Some(self.desk(*thread)?.project);
        let project = project
            .or_else(|| of(&select::current(self, window)?))
            .or_else(|| of(self.recent.first()?))
            .and_then(|id| self.project(id))
            .or(self.projects.first());
        // It begins once there is a folder for it.
        let Some(project) = project else {
            return vec![Effect::ChooseFolder(Purpose::NewThread(window, profile))];
        };
        let mut desk = Desk::first(&self.settings, project);
        if let Some(profile) = profile.and_then(|id| self.settings.profile(id)) {
            desk.setup = Setup::of(profile);
        }
        let id = self.add_thread(desk, now);
        let mut effects = self.show(window, Kind::Thread(id));
        effects.push(Effect::FocusComposer(id));
        effects
    }

    /// The same with this agent, whether it has a profile or not.
    fn start_with(
        &mut self,
        now: Millis,
        window: WindowId,
        agent: Agent,
        project: ProjectId,
    ) -> Vec<Effect> {
        let profile = self.settings.profile_with(agent).map(|of| of.id);
        let id = ThreadId(self.next_thread);
        let effects = self.start(now, window, profile, Some(project));
        if profile.is_none() {
            let default = self.offers.of(agent).catalog.default.clone();
            let (selector, effort) = default.unwrap_or_default();
            let setup = self.desk(id).map(|desk| &desk.setup);
            let setup = setup.map(|of| self.given_to(of, agent, selector, effort));
            if let (Some(desk), Some(setup)) = (self.desk_mut(id), setup) {
                desk.setup = setup;
            }
        }
        effects
    }

    /// `setup` as it is once `agent` has it, with this model of its. It goes by
    /// the first of that agent's profiles then, and may cost what that says.
    fn given_to(
        &self,
        setup: &Setup,
        agent: Agent,
        selector: SharedString,
        effort: Effort,
    ) -> Setup {
        let profile = self.settings.profile_with(agent);
        Setup {
            profile: profile.map_or(setup.profile, |of| of.id),
            agent,
            effort: catalog::effort_for(self, agent, &selector, effort),
            model: selector,
            permission: agent.permission_after(setup.agent, setup.permission),
            limits: profile.map_or(setup.limits, |of| of.limits),
        }
    }

    /// The thread goes on with `setup`, unless another agent has its
    /// conversation: that is for another thread.
    pub(super) fn set_up(&mut self, now: Millis, id: ThreadId, setup: Setup) -> Outcome {
        if stays_with(self, id, setup.agent).is_some() {
            return Reach::Nothing.into();
        }
        let Some(thread) = self.threads.get_mut(&id) else {
            return Reach::Nothing.into();
        };
        let mut effects = Vec::new();
        // What the one before still says is not to be taken for this one's.
        if thread.desk.setup.agent != setup.agent {
            effects.push(order(id, Command::Leave));
        }
        thread.limits_are(setup.limits);
        thread.desk.setup = setup;
        effects.extend(self.go_on(now, id));
        effects.extend(self.permit(id));
        effects.push(Effect::SaveWork);
        effects.into()
    }

    /// An empty thread, which no tab shows yet.
    pub(super) fn add_thread(&mut self, desk: Desk, now: Millis) -> ThreadId {
        let id = ThreadId(self.next_thread);
        self.next_thread += 1;
        self.threads.insert(id, Thread::new(id, desk, now));
        id
    }

    /// Whether what is typed for the thread can be sent. A question is
    /// answered in words: files alone are no answer. One that works for
    /// another is written to while it does.
    pub(crate) fn can_send(&self, id: ThreadId) -> bool {
        self.threads.get(&id).is_some_and(|thread| {
            let draft = &thread.desk.draft;
            let can = if thread.asks().is_some() {
                !draft.text.trim().is_empty()
            } else {
                !draft.is_empty()
                    && (thread.parent.is_none()
                        || thread.is_side_questions()
                        || thread.status.in_turn())
            };
            can && draft.is_whole() && commands::refusal(self, id).is_none()
        })
    }

    /// What is typed for the thread is to go this way, where a turn runs.
    fn sent(&mut self, now: Millis, id: ThreadId, way: Way) -> Outcome {
        // The app's own are not for the agent, and need not wait.
        if self.can_send(id)
            && let Some((name, rest)) = commands::own(self, id)
        {
            if let Some(desk) = self.desk_mut(id) {
                desk.draft.files = desk.draft.take().files;
            }
            return self.run(now, id, &name, &rest).into();
        }
        if (self.voice.spells(id) || self.can_send(id)) && !self.keeps_aim(now, id) {
            // What is spoken is written down, and waits as well.
            self.keep_words(id);
            let effects = if self.voice.spells(id) {
                self.finish(id)
            } else {
                Vec::new()
            };
            return Outcome {
                reach: Reach::Model,
                effects,
            };
        }
        let (waits, mut effects) = self.send_waits(id, way);
        if waits {
            return effects.into();
        }
        if !self.can_send(id) {
            return if effects.is_empty() {
                Reach::Nothing.into()
            } else {
                effects.into()
            };
        }
        if let Some(effect) = self.tell(id) {
            effects.push(effect);
            return effects.into();
        }
        let aim = self.aim(id);
        let Some(desk) = self.desk_mut(id) else {
            return Reach::Nothing.into();
        };
        let mut draft = desk.draft.take();
        draft.aim = Aimed::default();
        if self.threads.get(&id).is_some_and(Thread::is_side_questions) {
            draft = commands::asked(draft);
        }
        if !draft.is_empty() {
            effects.extend(self.send(now, id, draft, way, aim));
        }
        effects.into()
    }

    /// Sends it to what it is meant for: on a phone, by way of the computer.
    pub(super) fn send(
        &mut self,
        now: Millis,
        id: ThreadId,
        draft: Draft,
        way: Way,
        aim: Aim,
    ) -> Vec<Effect> {
        let says = self.says(id, &draft, way, aim);
        let effects = self.give(now, id, draft, way, aim);
        self.said(now, id, says);
        effects
    }

    fn give(&mut self, now: Millis, id: ThreadId, draft: Draft, way: Way, aim: Aim) -> Vec<Effect> {
        let mut effects = Vec::new();
        let steers = self.steers(id, &draft, way);
        let Some(thread) = self.threads.get_mut(&id) else {
            return effects;
        };
        // The end of the list is what the user now wants to see.
        thread.view.scroll = chat::Scroll::default();
        thread.hears(aside::News::Said);
        effects.push(Effect::SaveWork);
        if let Aim::Answer(request) = aim {
            // The files stay for the next message.
            let text = draft.message();
            thread.desk.draft.files.extend(draft.files);
            thread.replied(request, text.clone());
            effects.push(order(id, Command::Reply { request, text }));
        } else if steers {
            effects.extend(self.steer(now, id, draft));
        } else {
            effects.extend(self.enqueue(now, id, draft));
        }
        effects
    }

    /// Has the message sent once it can be.
    pub(super) fn enqueue(&mut self, now: Millis, id: ThreadId, draft: Draft) -> Option<Effect> {
        self.threads.get_mut(&id)?.enqueue(draft);
        self.go_on(now, id)
    }

    /// Begins a turn of the thread.
    fn prompt(&mut self, now: Millis, id: ThreadId, draft: Draft) -> Option<Effect> {
        let of = self.threads.get(&id)?;
        if let (true, Some(about)) = (of.is_side_questions(), of.works_for()) {
            let command = self.ask(now, id, &draft)?;
            let thread = self.threads.get_mut(&id)?;
            thread.prompted(now, draft.message(), draft.files);
            return Some(order(about, command));
        }
        let setup = self.setup(id)?;
        let text = draft.message();
        let through_capri = draft.through_capri;
        let files = draft.files.clone();
        let thread = self.threads.get_mut(&id)?;
        thread.began_with = Some((now, draft));
        thread.prompted(now, text.clone(), files.clone());
        thread.runs_with(&setup);
        if through_capri {
            thread.came_through_capri();
        }
        thread.runs_on = Some((setup.model.clone(), setup.effort));
        Some(order(id, Command::Prompt { text, files, setup }))
    }

    /// What the agent of the thread runs with.
    pub(super) fn setup(&self, id: ThreadId) -> Option<TurnSetup> {
        let thread = self.threads.get(&id)?;
        let chosen = &thread.desk.setup;
        let project = self.project(thread.desk.project)?;
        Some(TurnSetup {
            agent: chosen.agent,
            folder: project.folder.clone(),
            trust: project.trust.clone(),
            session: thread.session.clone(),
            model: chosen.model.clone(),
            effort: chosen.effort,
            permission: chosen.permission,
            limits: chosen.kept_to().1,
        })
    }

    /// The same for what is no reason for a new process.
    pub(super) fn runs_as(&self, id: ThreadId) -> Option<TurnSetup> {
        let mut setup = self.setup(id)?;
        if let Some(given) = self.threads.get(&id)?.runs_with {
            (setup.permission, setup.limits) = given;
        }
        Some(setup)
    }

    /// Has the agent of the thread keep to what was just chosen, where it has
    /// more or was told already that it is to have less.
    fn permit(&self, id: ThreadId) -> Option<Effect> {
        let thread = self.threads.get(&id)?;
        let binds = match thread.runs_with {
            Some((given, _)) => given > thread.desk.setup.permission || thread.outlives,
            // Its agent may still have to be asked for the past, and begins then.
            None => thread.known == Known::Reading,
        };
        let setup = self.setup(id).filter(|_| binds)?;
        Some(order(id, Command::Permit(setup)))
    }

    /// Asks the agent for what was said in the thread before.
    pub(super) fn read(&mut self, id: ThreadId) -> Option<Effect> {
        let of = self.threads.get(&id)?.is_side_questions();
        let about = self.threads.get(&id)?.works_for().filter(|_| of);
        // One that reads what was asked on the side is given that permission too.
        let setup = self.runs_as(about.unwrap_or(id))?;
        let thread = self.threads.get_mut(&id)?;
        thread.known = Known::Reading;
        if let Some(about) = about {
            self.threads.get_mut(&about)?.runs_with(&setup);
            return Some(order(about, Command::Side(SideOrder::Remember(setup))));
        }
        Some(match &thread.parent {
            Some(parent) => parent.order(SubagentOrder::Follow),
            None => order(id, Command::Remember(setup)),
        })
    }

    /// Sends the message that waited longest, if nothing keeps it.
    pub(super) fn go_on(&mut self, now: Millis, id: ThreadId) -> Option<Effect> {
        let thread = self.threads.get(&id)?;
        // A wait may end after the thread was archived.
        if thread.archived || thread.queue.is_empty() || !thread.can_go_on() {
            return None;
        }
        // What another program did with it comes before that.
        if thread.abreast == Abreast::Unsure {
            return self.readies(now, id);
        }
        // What was asked before could not be read, and would come after it.
        if thread.is_side_questions() && thread.known != Known::Whole {
            return self.read(id);
        }
        let chosen = thread.desk.setup.kept_to();
        let ends_them = thread.runs_with.is_some_and(|given| given != chosen);
        if ends_them && self.settings.subagents == RunningSubagents::Finish {
            match subagents::busy(self, id, now) {
                Busy::No => {}
                Busy::Until(then) => return Some(Effect::GoOnAfter(id, then - now)),
                Busy::Working => return None,
            }
        }
        let draft = self.threads.get_mut(&id)?.queue.remove(0).draft;
        self.prompt(now, id, draft)
    }

    /// Ends the thread's turn at once; what the agent still tells of it is
    /// passed over. What waited to be sent goes back to the composer:
    /// nothing runs after a stop, and nothing typed is lost.
    ///
    /// Only where a message is on its way into the turn it ends once the agent
    /// told whether it has that; or at once as well, stopped once more.
    pub(super) fn stop(&mut self, now: Millis, id: ThreadId) -> Vec<Effect> {
        self.keep_words(id);
        let Some(thread) = self.threads.get_mut(&id) else {
            return Vec::new();
        };
        if !thread.status.in_turn() {
            return Vec::new();
        }
        if thread.is_kept_by_folder() {
            // There is no turn, and nothing left that would begin one.
            thread.unqueue_all();
            return vec![Effect::SaveWork];
        }
        if !thread.stopping && !thread.steered.is_empty() {
            thread.stopping = true;
            thread.doing = "Stopping".into();
            thread.unqueue_all();
            return vec![order(id, Command::Stop), Effect::SaveWork];
        }
        thread.stopping = false;
        thread.apply(now, Event::TurnEnded(TurnOutcome::Stopped));
        // What waits goes back, and not out.
        thread.outgrew = false;
        thread.type_again();
        let project = thread.desk.project;
        let mut effects =
            if let Some(about) = thread.works_for().filter(|_| thread.is_side_questions()) {
                thread.unqueue_all();
                vec![
                    order(about, Command::Side(SideOrder::Stop)),
                    Effect::SaveWork,
                ]
            } else if let Some(parent) = &thread.parent {
                let (of, stop) = (parent.thread, parent.order(SubagentOrder::Stop));
                let next = self.go_on(now, of);
                [stop, Effect::SaveWork].into_iter().chain(next).collect()
            } else {
                thread.unqueue_all();
                vec![order(id, Command::Stop), Effect::SaveWork]
            };
        // The tool it was stopped in never tells that it ended.
        effects.extend(self.look_at(project));
        effects
    }

    /// The profile a thread runs with; none once that is gone, or is another
    /// agent's: the thread is with its own still.
    pub(crate) fn profile_of(&self, thread: &Thread) -> Option<&Profile> {
        let setup = &thread.desk.setup;
        let profile = self.settings.profile(setup.profile)?;
        (profile.agent == setup.agent).then_some(profile)
    }

    /// Closes the tab wherever it is open.
    pub(super) fn close_everywhere(&mut self, kind: Kind) -> Vec<Effect> {
        match self.windows.window_of(kind) {
            Some(window) => self.arrange(window, TabMessage::Close(kind)),
            None => Vec::new(),
        }
    }
}

// Selects.

/// The agent that has the conversation of the thread, where that is not
/// `other`: it cannot be chosen for it then.
pub(crate) fn stays_with(model: &Model, thread: ThreadId, other: Agent) -> Option<Agent> {
    let thread = model.threads.get(&thread)?;
    let agent = thread.desk.setup.agent;
    (other != agent && thread.is_kept()).then_some(agent)
}
