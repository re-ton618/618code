//! A thread: a conversation with one agent, what it does now, and what the
//! user is about to tell it.

mod entries;
mod passed_on;

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::aim::{Aim, Aimed};
use super::aside::Aside;
use super::context::Filled;
use super::conversation::{Answer, CallState, Conversation, Entry, EntryId, EntryKind, ToolCall};
use super::pasted::{Paste, is_in_file};
use super::recall::Recalled;
use super::settings::{Profile, ProfileId, Settings};
use super::spending::CameTo;
use super::steering::{Steered, TypedAgain, is_command};
use super::subagents::Parent;
use super::{Project, ProjectId, Reach, chat};
use crate::agent::{
    Ability, Agent, ApprovalRequest, CallId, Decision, Effort, Event, Limits, Millis, Past,
    Permission, PlanStep, Question, RequestId, Spent, StepState, ThreadId, Tool, TurnOutcome,
    TurnSetup,
};
use crate::format;

/// The title of a thread nothing was said in.
pub(crate) const UNTITLED: &str = "New thread";
/// The longest a title made of a first message gets, and one a model wrote:
/// OMP's own are no longer.
const TITLE_LENGTH: usize = 48;
const WRITTEN_TITLE_LENGTH: usize = 80;
/// How often a model is asked for one: where none came by then, none will.
const TITLES_ASKED: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    #[default]
    Idle,
    Running,
    /// It waits for the user to allow something.
    AwaitsApproval,
    /// It waits for the user to answer a question.
    AwaitsAnswer,
    /// It finished, and the user has not looked since.
    Done,
    Failed {
        /// The user looked at it since.
        seen: bool,
    },
}

impl Status {
    /// A turn is under way, whether or not it waits for the user.
    pub(crate) const fn in_turn(self) -> bool {
        matches!(
            self,
            Self::Running | Self::AwaitsApproval | Self::AwaitsAnswer
        )
    }

    pub(crate) const fn failed(self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    pub(crate) const fn awaits_user(self) -> bool {
        matches!(self, Self::AwaitsApproval | Self::AwaitsAnswer)
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Running => "Running",
            Self::AwaitsApproval => "Needs approval",
            Self::AwaitsAnswer => "Needs an answer",
            Self::Done => "Finished",
            Self::Failed { .. } => "Failed",
        }
    }
}

/// What a message is written with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Desk {
    pub(crate) draft: Draft,
    pub(crate) setup: Setup,
    pub(crate) project: ProjectId,
}

impl Desk {
    /// What a thread in `project` begins with: the default profile.
    pub(super) fn first(settings: &Settings, project: &Project) -> Self {
        Self {
            draft: Draft::default(),
            setup: Setup::of(settings.default_profile()),
            project: project.id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Draft {
    pub(crate) text: String,
    /// Where the files are that go with it.
    pub(crate) files: Vec<SharedString>,
    /// The long pastes that are folded; a mark stands for each in the text.
    pub(crate) pastes: Vec<Paste>,
    /// The message an arrow brought back, for as long as that is the text.
    pub(crate) recalled: Option<Recalled>,
    /// The user had Capri pass it on.
    pub(crate) through_capri: bool,
    /// They wrote it on a phone: it is typed again there and not here.
    pub(crate) from_phone: bool,
    /// What the text is meant for.
    pub(crate) aim: Aimed,
}

impl Draft {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }
}

/// Which agent answers, and how.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Setup {
    pub(crate) profile: ProfileId,
    pub(crate) agent: Agent,
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
    pub(crate) limits: Limits,
}

impl Setup {
    /// As the profile has it.
    pub(crate) fn of(profile: &Profile) -> Self {
        Self {
            profile: profile.id,
            agent: profile.agent,
            model: profile.model.clone(),
            effort: profile.effort,
            permission: profile.permission,
            limits: profile.limits,
        }
    }

    /// What its agent keeps to for as long as its process runs: others take a
    /// new one.
    pub(super) fn kept_to(&self) -> (Permission, Limits) {
        let limited = self.agent.can(Ability::SpendingLimit);
        let limits = if limited {
            self.limits
        } else {
            Limits::default()
        };
        (self.permission, limits)
    }
}

/// A message sent while a turn runs, or while the thread's subagents are
/// waited for: it goes out after that.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Queued {
    /// Its number, given once in a thread.
    pub(crate) id: u32,
    pub(crate) draft: Draft,
}

/// What the app knows of what was said in a thread. The agent keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Known {
    /// All of it.
    #[default]
    Whole,
    /// Nothing yet: nobody looked at it in this run.
    Unread,
    /// The agent was asked.
    Reading,
    /// The agent could not tell, and why.
    Lost(SharedString),
}

/// Whether what is known of a thread is all that was said in it by now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Abreast {
    /// It is: its agent tells of all there is.
    #[default]
    Yes,
    /// Nothing runs for it, and another program may go on with it.
    Unsure,
    /// Whether one did is being looked for: nothing is sent meanwhile.
    Asked,
}

#[derive(Debug)]
pub(crate) struct Thread {
    pub(crate) id: ThreadId,
    /// Of one that another thread's agent handed work to: whose it is.
    pub(crate) parent: Option<Parent>,
    pub(crate) title: SharedString,
    /// The turn under way gave it that.
    pub(super) titled: bool,
    /// It was written for it, and stays until its agent tells of another.
    pub(crate) title_written: bool,
    /// One was asked for in the turn under way, and how often in all.
    pub(super) title_asked: bool,
    pub(super) titles_asked: u8,
    /// What the agent knows the conversation by, once it has one.
    pub(crate) session: Option<SharedString>,
    pub(crate) known: Known,
    pub(crate) status: Status,
    /// What it does now, or what came of what it did last.
    pub(crate) doing: SharedString,
    /// When the turn under way began.
    pub(crate) turn_began: Option<Millis>,
    /// How many turns began in it, in this run or as they were told of.
    pub(super) turns_begun: u32,
    /// The agent began the last one by itself.
    pub(super) woke_by_itself: bool,
    /// What that turn took so far, of what is told in the conversation.
    pub(super) spent: Spent,
    /// When it last had something to show.
    pub(crate) changed_at: Millis,
    /// How much of the model's context it takes, in tokens.
    pub(crate) context_used: u32,
    pub(crate) archived: bool,
    /// The user is not told what is new in it ([`super::news`]).
    pub(crate) muted: bool,
    pub(crate) desk: Desk,
    /// What a text was meant for before the question that is open changed
    /// last, and when that was ([`super::aim`]).
    pub(super) aim_before: Option<(Aim, Millis)>,
    /// The permission and the limits its agent was last given, if it was told
    /// anything yet. Others take a new process.
    pub(super) runs_with: Option<(Permission, Limits)>,
    /// When its agent was last told to be there for what is typed
    /// ([`super::at_hand`]).
    pub(super) readied: Option<Millis>,
    pub(super) abreast: Abreast,
    /// Its agent begins for what is typed, and tells what can be typed after a
    /// slash as it does.
    pub(super) begins: bool,
    /// Something still works with more access than was chosen since.
    pub(super) outlives: bool,
    /// The user allowed something for as long as its process lives: more than
    /// the permission says goes unasked.
    pub(super) allowed_always: bool,
    /// The model and the effort of the last message.
    pub(super) runs_on: Option<(SharedString, Effort)>,
    pub(crate) queue: Vec<Queued>,
    /// What is on its way into the turn that runs, as it was sent.
    pub(crate) steered: Vec<Steered>,
    /// What was written on a phone and is not to be sent any more, until it is in
    /// the message box there.
    pub(crate) returned: Vec<Queued>,
    /// What was on its way as the app ended, and is typed again.
    pub(super) typed_again: Vec<TypedAgain>,
    /// The user stopped the turn while something was: it ends once the agent
    /// told what became of that.
    pub(super) stopping: bool,
    pub(super) next_queued: u32,
    /// The messages that went to the model in other words, by when: the
    /// agent keeps only those.
    pub(super) typed: BTreeMap<Millis, SharedString>,
    /// The message that began the last turn, until the agent is known to have
    /// it: one that ends in its first answer may have written nothing. And when,
    /// by the system's clock as that was then.
    pub(super) began_with: Option<(Millis, Draft)>,
    /// What is asked of its folder while it has no turn ([`super::trust`]).
    pub(crate) of_folder: Option<ApprovalRequest>,
    /// The messages that came through Capri, by when each was said: the agent
    /// does not know.
    pub(super) passed_on: Vec<(Millis, SharedString)>,
    /// The last message, where the agent did not take it: only the app has
    /// it then.
    pub(super) not_taken: Option<Draft>,
    /// What it was told to have come to of what it may cost.
    pub(super) limit: Option<CameTo>,
    /// How often it came to its limit, in this run of the app.
    pub(super) came_to_limit: u32,
    /// What it cost by then, in dollars, as far as its agent said.
    pub(super) cost: Option<f64>,
    /// Its turn is stopped by a limit that is not so any more, and what waits
    /// goes out after it.
    pub(super) outgrew: bool,
    /// When turns ended because of that. The agent does not keep it, and has
    /// them go on until the thread is used again.
    pub(super) limited: Vec<Millis>,
    pub(crate) conversation: Conversation,
    /// How its tab is looked at: kept here, it goes with the thread to
    /// another pane or window, and stays while no tab shows it.
    pub(crate) view: chat::View,
    /// Why it is out of the way, and when it was put or archived there.
    pub(crate) aside: Option<Aside>,
    pub(super) aside_at: Millis,
    /// What fills the model's context.
    pub(super) filled: Filled,
}

impl Thread {
    pub(crate) fn new(id: ThreadId, desk: Desk, now: Millis) -> Self {
        Self {
            id,
            parent: None,
            title: UNTITLED.into(),
            titled: false,
            title_written: false,
            title_asked: false,
            titles_asked: 0,
            session: None,
            known: Known::Whole,
            status: Status::Idle,
            doing: "No messages yet".into(),
            turn_began: None,
            turns_begun: 0,
            woke_by_itself: false,
            spent: Spent::default(),
            changed_at: now,
            context_used: 0,
            archived: false,
            muted: false,
            desk,
            aim_before: None,
            runs_with: None,
            readied: None,
            abreast: Abreast::Yes,
            begins: false,
            outlives: false,
            allowed_always: false,
            runs_on: None,
            queue: Vec::new(),
            steered: Vec::new(),
            returned: Vec::new(),
            typed_again: Vec::new(),
            stopping: false,
            next_queued: 0,
            typed: BTreeMap::new(),
            began_with: None,
            of_folder: None,
            passed_on: Vec::new(),
            not_taken: None,
            limit: None,
            cost: None,
            came_to_limit: 0,
            outgrew: false,
            limited: Vec::new(),
            conversation: Conversation::default(),
            view: chat::View::default(),
            aside: None,
            aside_at: now,
            filled: Filled::default(),
        }
    }

    /// The thread it works for or is about, where it is none of its own.
    pub(crate) fn works_for(&self) -> Option<ThreadId> {
        self.parent.as_ref().map(|parent| parent.thread)
    }

    /// Something was said in it.
    pub(crate) fn begun(&self) -> bool {
        self.session.is_some() || !self.conversation.is_empty()
    }

    /// Its agent has the conversation, and no other can go on with it.
    pub(crate) fn is_kept(&self) -> bool {
        self.session.is_some() || self.status.in_turn()
    }

    /// What its agent is given from now on.
    pub(super) fn runs_with(&mut self, setup: &TurnSetup) {
        let runs_with = Some((setup.permission, setup.limits));
        // Another takes another process.
        self.allowed_always &= self.runs_with == runs_with;
        self.runs_with = runs_with;
        self.outlives = false;
    }

    /// Its agent told what works in it still has, or that nothing does.
    pub(super) fn still_runs_with(&mut self, runs_with: Option<(Permission, Limits)>) {
        let chosen = self.desk.setup.permission;
        // One that was begun since is not the one that is gone.
        if runs_with.is_some() || self.runs_with.is_some_and(|(given, _)| given > chosen) {
            self.runs_with = runs_with;
        }
        self.outlives = self.runs_with.is_some_and(|(given, _)| given > chosen);
    }

    /// What was said in it before is on its way, and comes before what is sent.
    pub(super) fn is_read(&self) -> bool {
        self.known == Known::Reading || self.abreast == Abreast::Asked
    }

    /// Nothing of its own keeps what waits to be sent.
    pub(crate) fn can_go_on(&self) -> bool {
        !self.status.in_turn()
            && self.limit != Some(CameTo::Limit)
            && !self.is_read()
            && self.steered.is_empty()
            && !self.stopping
    }

    /// Takes in what was said before this run of the app.
    pub(super) fn remember(&mut self, past: Result<Vec<Past>, SharedString>) {
        let past = match past {
            Ok(past) => past,
            Err(why) => {
                self.known = Known::Lost(why);
                return;
            }
        };
        self.known = Known::Whole;
        self.forget_taken(&past);
        let known = self.said();
        let changed_at = self.changed_at;
        let prompts = past.iter().filter_map(|past| match past {
            Past::Prompt { at, text } => Some((*at, self.as_typed(*at, text))),
            _ => None,
        });
        let through_capri = match self.passed_on.is_empty() {
            true => Vec::new(),
            false => passed_on::among(&self.passed_on, &prompts.collect::<Vec<_>>()),
        };
        let mut place = 0;
        for past in past {
            match past {
                Past::Prompt { at, text } => {
                    let text = self.as_typed(at, &text);
                    self.prompted(at, text, Vec::new());
                    let is_hers = through_capri.contains(&place);
                    place += 1;
                    if is_hers {
                        self.mark_passed_on();
                    }
                }
                Past::Answered {
                    at,
                    question,
                    answer,
                } => {
                    let asked = Question {
                        request: RequestId(0),
                        text: question,
                        choices: Vec::new(),
                        many: false,
                    };
                    self.close_text(at);
                    self.conversation.push(
                        at,
                        EntryKind::Question {
                            asked,
                            answer: Answer::Given(answer),
                        },
                    );
                }
                Past::Event {
                    at,
                    event: Event::Woke,
                } => self.woke(at),
                Past::Event { at, event } => {
                    let at = match event {
                        Event::TurnEnded(TurnOutcome::Stopped) => self.limited_at(at),
                        _ => at,
                    };
                    self.apply(at, event);
                }
            }
        }
        self.recall_from(known);
        if self.limit == Some(CameTo::Limit) {
            self.waits_at_limit();
        }
        // It is no news, and its pictures are what they were by now.
        self.seen();
        drop(self.conversation.take_pictured());
        self.changed_at = changed_at;
    }

    /// All there is of it. A field that is new has to be thought of here: either
    /// it is the same in a thread that is begun anew and after a start of the app,
    /// or there is a reason.
    #[cfg(test)]
    pub(crate) fn whole(&self) -> Vec<(&'static str, String)> {
        macro_rules! parts {
            ($($same:ident),*) => {{
                let Self {
                    conversation,
                    // Messages have other numbers in each run.
                    next_queued: _,
                    // What an agent that may run still was given: after a start
                    // of the app none does.
                    runs_with: _,
                    // After a start its agent is there as its tab shows, where a
                    // draft is kept, and is asked apart what comes after a slash.
                    readied: _,
                    begins: _,
                    $($same),*
                } = self;
                let entries = conversation.iter().map(|(_, of)| of.as_told());
                let said = (entries.collect::<Vec<_>>(), conversation.turns());
                vec![
                    ("conversation", format!("{said:?}")),
                    $((stringify!($same), format!("{:?}", $same))),*
                ]
            }};
        }
        parts! {
            id, parent, title, titled, title_written, title_asked, titles_asked,
            session, known, status, doing, turn_began, turns_begun, woke_by_itself,
            spent, changed_at, context_used, archived, muted, desk, aim_before,
            abreast, outlives, allowed_always, runs_on, queue, steered, returned,
            typed_again, stopping, typed, began_with, of_folder, passed_on, not_taken, limit,
            came_to_limit, cost, outgrew, limited, view, aside, aside_at, filled
        }
    }

    /// The message the agent has for `text`, as the user typed it.
    fn as_typed(&self, at: Millis, text: &SharedString) -> SharedString {
        let typed = self.typed.get(&at).filter(|of| !is_in_file(of));
        typed.unwrap_or(text).clone()
    }

    /// The user looks at it: how it ended is no news any more. One that
    /// failed still says so.
    pub(crate) fn seen(&mut self) {
        self.status = match self.status {
            Status::Done => Status::Idle,
            Status::Failed { .. } => Status::Failed { seen: true },
            status => status,
        };
    }

    /// The user's message begins a turn.
    pub(crate) fn prompted(&mut self, at: Millis, text: SharedString, files: Vec<SharedString>) {
        if self.title == UNTITLED && !self.title_written {
            self.title = title_of(&text, TITLE_LENGTH);
            self.titled = true;
        }
        self.not_taken = None;
        // It is asked again, for the turn.
        self.of_folder = None;
        self.conversation.push(at, EntryKind::said(text, files));
        self.status = Status::Running;
        self.doing = "Starting".into();
        // It may be for one that works.
        if self.turn_began.is_none() {
            self.turn_began = Some(at);
            self.turns_begun += 1;
            self.woke_by_itself = false;
        }
        self.changed_at = at;
    }

    /// The user's message is a part of the turn that goes on.
    pub(super) fn said_meanwhile(
        &mut self,
        at: Millis,
        text: SharedString,
        files: Vec<SharedString>,
    ) {
        self.conversation.push(at, EntryKind::said(text, files));
        self.go_on("Working");
    }

    /// Gives a message that is to be sent its number.
    pub(super) fn number(&mut self, draft: Draft) -> Queued {
        self.next_queued += 1;
        Queued {
            id: self.next_queued,
            draft,
        }
    }

    pub(super) fn enqueue(&mut self, draft: Draft) {
        let queued = self.number(draft);
        self.queue.push(queued);
    }

    /// What waited to be sent goes back to the composer it was written in, before
    /// what is typed there.
    pub(super) fn unqueue_all(&mut self) {
        let waited = std::mem::take(&mut self.queue);
        self.type_before(waited);
    }

    /// The same for what was on its way into the turn.
    pub(super) fn type_again(&mut self) {
        let steered = std::mem::take(&mut self.steered);
        let wanted = steered.into_iter().filter(|of| !of.taken_back);
        self.type_before(wanted.map(|of| of.message).collect());
    }

    fn type_before(&mut self, messages: Vec<Queued>) {
        let messages = messages.into_iter();
        let (there, messages): (Vec<_>, Vec<_>) = messages.partition(|of| of.draft.from_phone);
        self.returned.extend(there);
        if messages.is_empty() {
            return;
        }
        let typed = std::mem::take(&mut self.desk.draft);
        let messages = messages.into_iter().map(|message| message.draft);
        self.desk.draft = Draft::join(messages, typed);
    }

    /// What the user began the last turn with, to be sent again. What they
    /// said while it went on is known to the agent.
    pub(super) fn last_message(&self) -> Option<Draft> {
        let entries = || self.conversation.iter().rev();
        let is_end = |entry: &Entry| matches!(entry.kind, EntryKind::TurnEnd { .. });
        let of_turn = entries()
            .skip_while(|(_, entry)| is_end(entry))
            .take_while(|(_, entry)| !is_end(entry));
        let first = of_turn.filter(|(_, entry)| entry.kind.is_users()).last();
        let mut entries = first.into_iter().chain(entries());
        entries.find_map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, files, .. } => Some(Draft {
                text: text.to_string(),
                files: files.clone(),
                ..Draft::default()
            }),
            _ => None,
        })
    }

    /// What the user has not answered yet, the last asked first.
    pub(crate) fn awaited(&self) -> Option<EntryId> {
        self.conversation
            .iter()
            .rev()
            .find(|(_, entry)| entry.kind.awaits_user())
            .map(|(id, _)| id)
    }

    /// What waits for the user in the turn that runs, the last asked first.
    /// What was asked in one that is to stop is answered no more.
    fn all_awaited(&self) -> impl Iterator<Item = &EntryKind> {
        let waits = self.status.awaits_user() && !self.stopping;
        let entries = self.conversation.iter().rev().filter(move |_| waits);
        entries
            .map(|(_, entry)| &entry.kind)
            // What an earlier turn asked was withdrawn with it.
            .take_while(|kind| !matches!(kind, EntryKind::TurnEnd { .. }))
            .filter(|kind| kind.awaits_user())
    }

    /// The questions that are open, the last asked first, whatever there is to
    /// be allowed too.
    pub(super) fn questions(&self) -> impl Iterator<Item = &Question> {
        self.all_awaited().filter_map(|kind| match kind {
            EntryKind::Question { asked, .. } => Some(asked),
            _ => None,
        })
    }

    /// The question that is open, the last asked of several: what is written
    /// from now on answers it. What was begun before has its own aim
    /// ([`super::aim`]).
    pub(crate) fn asks(&self) -> Option<&Question> {
        self.questions().next()
    }

    /// Whether what is called so still waits for the user.
    pub(super) fn is_asked(&self, request: RequestId) -> bool {
        let mut awaited = self.all_awaited();
        let of_folder = self.of_folder.iter().any(|asked| asked.request == request);
        of_folder
            || awaited.any(|kind| match kind {
                EntryKind::Approval { asked, .. } => asked.request == request,
                EntryKind::Question { asked, .. } => asked.request == request,
                _ => false,
            })
    }

    /// The user decided what was asked for; whether it was still open.
    pub(super) fn decided(&mut self, request: RequestId, decision: Decision) -> bool {
        let open = |kind: &EntryKind| {
            matches!(kind, EntryKind::Approval { asked, answer: Answer::Awaited }
                if asked.request == request)
        };
        let Some(entry) = self.conversation.edit(open) else {
            return false;
        };
        if let EntryKind::Approval { answer, .. } = &mut entry.kind {
            *answer = Answer::Given(decision);
        }
        self.go_on("Working");
        true
    }

    /// The user answered what was asked; whether it was still open.
    pub(super) fn replied(&mut self, request: RequestId, text: SharedString) -> bool {
        let open = |kind: &EntryKind| {
            matches!(kind, EntryKind::Question { asked, answer: Answer::Awaited }
                if asked.request == request)
        };
        let Some(entry) = self.conversation.edit(open) else {
            return false;
        };
        if let EntryKind::Question { answer, .. } = &mut entry.kind {
            *answer = Answer::Given(text);
        }
        self.go_on("Working");
        true
    }

    /// Its folder brings what `asked` is about: its turn waits for that, or
    /// what the user looks at in it.
    pub(super) fn asks_of_folder(&mut self, at: Millis, asked: &ApprovalRequest) {
        self.lets_go_of_folder();
        if self.status.in_turn() {
            self.withdrawn(asked.request);
            self.apply(at, Event::ApprovalAsked(asked.clone()));
        } else {
            self.of_folder = Some(asked.clone());
        }
    }

    /// What it asks of its folder, if it does.
    pub(super) fn asked_of_folder(&self) -> Option<&ApprovalRequest> {
        let awaited = || match &self.conversation.get(self.awaited()?)?.kind {
            EntryKind::Approval { asked, .. } => Some(asked),
            _ => None,
        };
        let is = |asked: &&ApprovalRequest| asked.request == RequestId::FOLDER;
        self.of_folder.as_ref().or_else(|| awaited().filter(is))
    }

    /// The user answered that; whether it was asked here.
    pub(super) fn answered_of_folder(&mut self, decision: Decision) -> bool {
        self.lets_go_of_folder() || self.decided(RequestId::FOLDER, decision)
    }

    /// A message waits for that answer, behind what was said before: it needs
    /// the user as a turn does, though there is none yet.
    pub(super) fn is_kept_by_folder(&self) -> bool {
        self.of_folder.is_some() && self.status == Status::AwaitsApproval
    }

    /// Whether that began or ended just now.
    pub(super) fn is_kept_or_not(&mut self, now: Millis) -> bool {
        let keeps = !self.queue.is_empty() && self.is_read();
        if self.is_kept_by_folder() == (keeps && self.of_folder.is_some()) {
            return false;
        }
        if keeps && let Some(asked) = self.of_folder.clone() {
            self.apply(now, Event::ApprovalAsked(asked));
        } else {
            let asked = self.of_folder.clone();
            self.lets_go_of_folder();
            self.of_folder = asked;
        }
        true
    }

    /// Nothing waits any more for what is asked outside of a turn; whether that
    /// was so.
    pub(super) fn lets_go_of_folder(&mut self) -> bool {
        if self.is_kept_by_folder() {
            self.conversation.take_back_question();
            (self.status, self.doing) = (Status::Idle, "Idle".into());
        }
        self.of_folder.take().is_some()
    }

    /// The agent no longer waits for this.
    fn withdrawn(&mut self, request: RequestId) {
        let open = |kind: &EntryKind| match kind {
            EntryKind::Approval { asked, answer } => {
                asked.request == request && *answer == Answer::Awaited
            }
            EntryKind::Question { asked, answer } => {
                asked.request == request && *answer == Answer::Awaited
            }
            _ => false,
        };
        if let Some(entry) = self.conversation.edit(open) {
            entry.kind.withdraw();
        }
        self.go_on("Working");
    }

    /// It is at `doing`, but while something else it asked still waits for
    /// the user: that is what it does then.
    fn go_on(&mut self, doing: impl Into<SharedString>) {
        if self.stopping {
            return;
        }
        let awaited = self
            .awaited()
            .and_then(|entry| self.conversation.get(entry))
            .map(|entry| &entry.kind);
        (self.status, self.doing) = match awaited {
            Some(EntryKind::Approval { asked, .. }) => {
                (Status::AwaitsApproval, wish(&asked.tool).into())
            }
            Some(EntryKind::Question { asked, .. }) => {
                let asks = asked.text.lines().next().unwrap_or_default();
                (Status::AwaitsAnswer, asks.to_owned().into())
            }
            _ => (Status::Running, doing.into()),
        };
    }

    /// The agent began a turn by itself.
    pub(super) fn woke(&mut self, at: Millis) {
        self.status = Status::Running;
        self.doing = "Working".into();
        self.turn_began = Some(at);
        self.turns_begun += 1;
        self.woke_by_itself = true;
        self.changed_at = at;
    }

    /// Takes what the agent told at `at`, and tells who is to hear of it.
    pub(crate) fn apply(&mut self, at: Millis, event: Event) -> Reach {
        match event {
            Event::ThinkingChunk(chunk) => return self.more_thought(at, chunk),
            Event::TextChunk(chunk) => return self.more_text(at, chunk),
            Event::ToolOutput { call, output } => {
                if let Some(of) = self.call(call) {
                    of.output = output;
                }
                return Reach::Entries;
            }
            Event::TextEnded => self.close_text(at),
            Event::ToolStarted { call, tool } => {
                self.close_text(at);
                self.go_on(format!("{} {}", tool.doing(), one_line(&tool.target())));
                self.conversation.push(
                    at,
                    EntryKind::Tool(ToolCall {
                        call,
                        tool,
                        output: String::new(),
                        state: CallState::Running,
                    }),
                );
            }
            Event::ToolChanged { call, tool } => {
                let asks = |kind: &EntryKind| matches!(kind, EntryKind::Approval { asked, .. } if asked.call == Some(call));
                if let Some(entry) = self.conversation.edit(asks)
                    && let EntryKind::Approval { asked, .. } = &mut entry.kind
                {
                    asked.tool = tool.clone();
                }
                if let Some(of) = self.call(call) {
                    of.tool = tool;
                }
            }
            Event::ToolEnded { call, succeeded } => {
                let of_call =
                    |kind: &EntryKind| matches!(kind, EntryKind::Tool(tool) if tool.call == call);
                if let Some(entry) = self.conversation.edit(of_call)
                    && let EntryKind::Tool(tool) = &mut entry.kind
                {
                    tool.state = CallState::Ended {
                        succeeded,
                        took: at - entry.at,
                    };
                }
                self.go_on("Working");
            }
            Event::PlanChanged(steps) => self.plan(at, steps),
            Event::ApprovalAsked(asked) => {
                self.close_text(at);
                self.conversation.push(
                    at,
                    EntryKind::Approval {
                        asked,
                        answer: Answer::Awaited,
                    },
                );
                self.go_on("");
            }
            Event::QuestionAsked(asked) => {
                self.close_text(at);
                self.conversation.push(
                    at,
                    EntryKind::Question {
                        asked,
                        answer: Answer::Awaited,
                    },
                );
                self.go_on("");
            }
            Event::Withdrawn(request) => self.withdrawn(request),
            Event::Doing(what) => self.go_on(what),
            Event::Reworded { at } => {
                let said = self.conversation.iter().rev();
                let typed = said.filter_map(|(_, entry)| match &entry.kind {
                    EntryKind::User { text, .. } => Some(text.clone()),
                    _ => None,
                });
                self.typed.extend(typed.map(|text| (at, text)).take(1));
                return Reach::Nothing;
            }
            Event::NotTaken => {
                self.began_with = None;
                self.not_taken = self.last_message();
                self.was_not_taken();
                return Reach::Nothing;
            }
            Event::Printed(text) => self.told(at, EntryKind::Printed(text.into())),
            Event::MadeRoom(room) => self.told(at, EntryKind::MadeRoom(room)),
            Event::ContextChanged { used } => self.context_used = used,
            Event::Spent(more) => {
                // Told once the turn ends.
                self.spent += more;
                return Reach::Nothing;
            }
            // These are of the thread, not of a turn of it.
            Event::SessionNamed(_)
            | Event::Titled(_)
            | Event::ModelNamed(_)
            | Event::Remembered(_)
            | Event::Rests
            | Event::Abreast
            | Event::Changed
            | Event::Slashes(_)
            | Event::Woke
            | Event::Steered(_)
            | Event::NotSteered(_)
            | Event::Side(_)
            | Event::LimitNear
            | Event::LimitReached { .. }
            | Event::Subagent { .. }
            | Event::RunsWith(_)
            | Event::Brings(_)
            | Event::ContextTold(_) => {
                return Reach::Nothing;
            }
            Event::TurnEnded(outcome) => self.end(at, outcome),
        }
        self.changed_at = at;
        Reach::Model
    }

    /// Whether files may be others once this call ended.
    pub(super) fn changes_files(&self, call: CallId) -> bool {
        let mut entries = self.conversation.iter().rev();
        let tool = entries.find_map(|(_, entry)| match &entry.kind {
            EntryKind::Tool(of) if of.call == call => Some(&of.tool),
            _ => None,
        });
        tool.is_some_and(Tool::changes_files)
    }

    fn call(&mut self, call: CallId) -> Option<&mut ToolCall> {
        let of_call = |kind: &EntryKind| matches!(kind, EntryKind::Tool(tool) if tool.call == call);
        match &mut self.conversation.edit(of_call)?.kind {
            EntryKind::Tool(tool) => Some(tool),
            _ => None,
        }
    }

    fn end(&mut self, at: Millis, outcome: TurnOutcome) {
        (self.status, self.doing) = match &outcome {
            TurnOutcome::Finished => (Status::Done, "Finished".into()),
            TurnOutcome::Stopped => (Status::Idle, "Stopped".into()),
            TurnOutcome::Failed(why) => (Status::Failed { seen: false }, why.clone()),
        };
        if outcome == TurnOutcome::Stopped && self.limit == Some(CameTo::Limit) {
            self.waits_at_limit();
        }
        // A turn that failed may have done so as the agent ended. A command is
        // not looked for: the past has nothing of one, whatever became of it.
        let failed = matches!(outcome, TurnOutcome::Failed(_));
        self.began_with
            .take_if(|(_, draft)| !failed || is_command(draft));
        self.title_asked = false;
        let took = at - self.turn_began.take().unwrap_or(at);
        let spent = std::mem::take(&mut self.spent);
        // One that works for another is told of though nobody reads it: what
        // was said in it has its end too, once that is asked for.
        if self.parent.is_some() && self.known != Known::Whole {
            return;
        }
        self.close_text(at);
        // What the end came in the middle of.
        while let Some(entry) = self.conversation.edit_open() {
            match &mut entry.kind {
                EntryKind::Tool(tool) => tool.state = CallState::Stopped,
                kind => kind.withdraw(),
            }
        }
        // Nor does anything of its plan go on.
        let doing = |step: &PlanStep| step.state == StepState::Doing;
        let is_plan =
            |kind: &EntryKind| matches!(kind, EntryKind::Plan(steps) if steps.iter().any(doing));
        if let Some(entry) = self.conversation.edit(is_plan)
            && let EntryKind::Plan(steps) = &mut entry.kind
        {
            for step in steps.iter_mut().filter(|step| doing(step)) {
                step.state = StepState::Waiting;
            }
        }
        // Its agent woke only to be told that it may cost no more, and keeps
        // nothing of that.
        let last = self.conversation.last();
        let is_end = |(_, entry): (_, &Entry)| matches!(entry.kind, EntryKind::TurnEnd { .. });
        if (self.is_at_limit() || self.outgrew) && last.is_some_and(is_end) {
            return;
        }
        let end = EntryKind::TurnEnd {
            outcome,
            took,
            spent,
        };
        self.conversation.push(at, end);
        self.view.turn_ended(&self.conversation);
        if std::mem::take(&mut self.titled) && self.only_printed() {
            self.title = UNTITLED.into();
        }
    }
}

impl Thread {
    /// Takes a title that a model wrote for it; whether that is news. One that
    /// works for another, or is about it, is called after that.
    pub(super) fn take_title(&mut self, title: &str) -> bool {
        let title = title_of(&format::visible(title), WRITTEN_TITLE_LENGTH);
        let known = self.title_written && self.title == title;
        if self.parent.is_some() || title.is_empty() || known {
            return false;
        }
        self.title = title;
        (self.title_written, self.titled) = (true, false);
        true
    }

    /// Whether one is to be asked for now that its agent answers: once in a
    /// turn and a few times in all, until there is one.
    pub(super) fn wants_title(&mut self) -> bool {
        let wants = self.parent.is_none()
            && !self.title_written
            && !self.title_asked
            && self.titles_asked < TITLES_ASKED;
        if wants {
            self.title_asked = true;
            self.titles_asked += 1;
        }
        wants
    }

    /// What the user said that tells what it is about: how it began, and the
    /// last.
    pub(crate) fn said_first_and_last(&self) -> Vec<SharedString> {
        let mut said = self
            .conversation
            .iter()
            .filter_map(|(_, entry)| match &entry.kind {
                EntryKind::User { text, .. } if !text.trim().is_empty() => Some(text),
                _ => None,
            });
        let first = said.next();
        first.into_iter().chain(said.next_back()).cloned().collect()
    }

    /// Whether a command that no agent was needed for is all there was to the
    /// last turn: what it says is not what the thread is about.
    fn only_printed(&self) -> bool {
        let turns = self.conversation.turns();
        let empty = turns.last().is_some_and(|turn| turn.first == turn.end);
        !empty && self.has_no_answer()
    }

    /// Whether no agent did or said anything in the last turn: a command that
    /// needed none printed something, or nothing.
    pub(super) fn has_no_answer(&self) -> bool {
        let printed = |entry: &Entry| matches!(entry.kind, EntryKind::Printed(_));
        self.conversation.turns().last().is_some_and(|turn| {
            let done = self.conversation.between(turn.first, turn.end);
            done.iter().all(printed)
        })
    }
}

/// What an agent that asks for `tool` wants to do.
pub(super) fn wish(tool: &Tool) -> String {
    let verb = match tool {
        Tool::Command { .. } | Tool::Brought(_) => "run",
        Tool::Read { .. } => "read",
        Tool::Search { .. } => "search for",
        Tool::Edit(_) => "edit",
        Tool::Write(_) => "write",
        Tool::Other { .. } => "use",
    };
    format!("Wants to {verb} {}", one_line(&tool.target()))
}

/// Text of several lines as one.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first line of `text`, cut at a word where it has more than `most`
/// letters.
fn title_of(text: &str, most: usize) -> SharedString {
    let line = text.trim().lines().next().unwrap_or_default().trim();
    if line.chars().count() <= most {
        return SharedString::from(line.to_owned());
    }
    let cut: String = line.chars().take(most).collect();
    let whole = cut
        .rsplit_once(' ')
        .map_or(cut.as_str(), |(words, _)| words);
    SharedString::from(format!("{}\u{2026}", whole.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::{TITLE_LENGTH, title_of};

    #[test]
    fn a_title_is_the_first_line_cut_at_a_word() {
        let title_of = |text| title_of(text, TITLE_LENGTH);
        assert_eq!(title_of("  Fix login \nplease").as_str(), "Fix login");
        assert_eq!(
            title_of("The login form throws away the address when the password is wrong").as_str(),
            "The login form throws away the address when the\u{2026}"
        );
    }
}
