//! What is asked of the user's threads from outside the app, by the `618code`
//! command ([`crate::cli`]): how they are, and to send one a message.
//!
//! A message goes by the rules of the message box, with less that it can do.
//! To a thread that waits for the user it would be the answer, so it is
//! refused: only the user answers. A command could change what the thread may
//! do, or OMP's settings, so only one that is a skill goes. What is typed in
//! the thread stays as it is, and so does what the user reads there.
//!
//! An agent has a shell and so may be who asks. It cannot write to its own
//! thread, where that would be the user's word for what it wants to do, nor to
//! one that may do more than its own. One where the user allowed something
//! always may do everything here, as nobody knows what comes under that. What
//! it writes says who it is from.

use super::aim::Aim;
use super::aside::Shelf;
use super::chat::Scroll;
use super::chrome::Group;
use super::commands::{self, Refusal as NotSent};
use super::conversation::EntryKind;
use super::settings::Sending;
use super::steering::{self, Way};
use super::subagents::Busy;
use super::tabs::Kind;
use super::thread::{Abreast, Draft, Known, Thread};
use super::{Effect, Millis, Model, Outcome, Reach, Status, ThreadId, WindowId};
use super::{aside, select, subagents};
use crate::agent::{Permission, SKILLS, TurnOutcome, command_in};
use crate::instance::said::{Line, One, Outcome as Ended, Refusal, State, Went, Whole, Why};
use crate::instance::{self, Asker};

/// The most of what an agent said last that is told, in letters.
const MOST_SAID: usize = 100_000;

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The thread is to be in front, in a window.
    Opened(ThreadId),
    /// The thread is told something, if that is not refused.
    Sent(ThreadId, Letter),
}

/// What a thread is to be told.
#[derive(Debug, Clone)]
pub(crate) struct Letter {
    pub(crate) text: String,
    /// Where a turn runs: into it, or after it. None for as Settings has it.
    pub(crate) way: Option<Sending>,
    pub(crate) from: Asker,
}

/// The time, for what is told of a thread.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Time {
    /// When the app started, in milliseconds of the system's clock.
    pub(crate) epoch: Millis,
    /// Since then.
    pub(crate) now: Millis,
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Opened(id) => {
            let tab = Kind::Thread(id);
            let mut effects = model.show(WindowId::MAIN, tab);
            let home = model.windows.window_of(tab).unwrap_or(WindowId::MAIN);
            // Who asks looks at a terminal, whatever had the keyboard last.
            let front = Effect::FocusWindow(home);
            if !effects.contains(&front) {
                effects.push(front);
            }
            effects.into()
        }
        Message::Sent(id, letter) => {
            if refusal(model, id, &letter).is_some() {
                return Reach::Nothing.into();
            }
            model.send_letter(now, id, letter).into()
        }
    }
}

impl Model {
    fn send_letter(&mut self, now: Millis, id: ThreadId, letter: Letter) -> Vec<Effect> {
        let Letter { text, way, from } = letter;
        let title = |of: ThreadId| select::tab_title(self, Kind::Thread(of));
        let text = match from {
            Asker::Agent(from) => instance::signed(from, &title(from), &text),
            Asker::User | Asker::Unknown => text,
        };
        let way = match way {
            Some(way) if way != self.settings.sending => Way::Other,
            _ => Way::Set,
        };
        self.write_to(now, id, written(text), way)
    }

    /// Sends a message that was not written in the thread's own box. What is
    /// typed there stays, and so does what the user looks at.
    pub(super) fn write_to(
        &mut self,
        now: Millis,
        id: ThreadId,
        draft: Draft,
        way: Way,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        // It goes out once what was said before is read, or that would come
        // after it.
        if self
            .threads
            .get(&id)
            .is_some_and(|of| of.known == Known::Unread)
        {
            effects.extend(self.read(id));
        }
        let scroll = self.threads.get(&id).map(|of| of.view.scroll);
        effects.extend(self.send(now, id, draft, way, Aim::Message));
        // The user may be reading there.
        if let Some(thread) = self.threads.get_mut(&id) {
            thread.view.scroll = scroll.unwrap_or(Scroll::End);
        }
        effects
    }
}

fn written(text: String) -> Draft {
    Draft {
        text,
        ..Draft::default()
    }
}

/// To who may be an agent, and does what those may not.
pub(crate) fn unknown() -> Refusal {
    let error = "The process that asks is gone, so it cannot be told whether the user does.";
    refused(Why::OnlyUser, error)
}

fn refused(why: Why, error: impl Into<String>) -> Refusal {
    Refusal::new(why, error)
}

/// The thread as an error names it.
fn named(thread: &Thread) -> String {
    format!("Thread {}, \u{201c}{}\u{201d},", thread.id.0, thread.title)
}

// Selects.

/// The thread that is meant by its number, or by how its title begins, where
/// that fits one only. All of a title goes before the beginning of another.
pub(crate) fn find(model: &Model, name: &str) -> Result<ThreadId, Refusal> {
    let name = name.trim();
    let none = |error: String| Err(refused(Why::NoThread, error));
    if name.is_empty() {
        return none("No thread is named.".to_owned());
    }
    // One that is a number is never taken for a title: a script means the
    // thread that had it, which may be gone.
    if name.bytes().all(|byte| byte.is_ascii_digit()) {
        let id = name.parse().ok().map(ThreadId);
        return match id.and_then(|id| model.threads.get(&id)) {
            None => none(format!("There is no thread {name}.")),
            Some(thread) => match thread.works_for() {
                Some(of) => none(format!("{name} is not a thread but a part of {}.", of.0)),
                None => Ok(thread.id),
            },
        };
    }
    let wanted = name.to_lowercase();
    let titles = select::own(model).map(|thread| (thread, thread.title.to_lowercase()));
    let begin: Vec<_> = titles.filter(|(_, of)| of.starts_with(&wanted)).collect();
    let whole: Vec<_> = begin.iter().filter(|(_, of)| *of == wanted).collect();
    let fits = if whole.is_empty() {
        begin.iter().map(|(thread, _)| *thread).collect()
    } else {
        whole.iter().map(|(thread, _)| *thread).collect::<Vec<_>>()
    };
    match fits[..] {
        [] => none(format!("No thread is called \u{201c}{name}\u{201d}.")),
        [one] => Ok(one.id),
        _ => {
            let mut error = format!("Several threads are called \u{201c}{name}\u{201d}:");
            for thread in fits {
                let project = model.project(thread.desk.project);
                let project = project.map(|of| of.name.as_str()).unwrap_or_default();
                error.push_str(&format!(
                    "\n  {}  {} ({project})",
                    thread.id.0, thread.title
                ));
            }
            Err(refused(Why::SeveralThreads, error))
        }
    }
}

/// Why a thread takes no message that the user did not write in its own box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closed {
    Archived,
    /// It waits for the user to allow something, or to answer: it would take
    /// a message for that.
    Approval,
    Answer,
}

pub(super) fn closed(thread: &Thread) -> Option<Closed> {
    match thread.status {
        _ if thread.archived => Some(Closed::Archived),
        Status::AwaitsApproval => Some(Closed::Approval),
        Status::AwaitsAnswer => Some(Closed::Answer),
        _ => None,
    }
}

/// Why the thread is not to be told this; none where it is.
pub(crate) fn refusal(model: &Model, id: ThreadId, letter: &Letter) -> Option<Refusal> {
    let Some(thread) = model.threads.get(&id).filter(|of| of.parent.is_none()) else {
        return Some(refused(
            Why::NoThread,
            format!("There is no thread {}.", id.0),
        ));
    };
    let name = named(thread);
    if letter.text.trim().is_empty() {
        return Some(refused(Why::Refused, "There is nothing to send."));
    }
    if letter.from == Asker::Unknown {
        return Some(unknown());
    }
    if let Asker::Agent(from) = letter.from {
        if from == id {
            let error = "An agent cannot write to its own thread: that is for the user.";
            return Some(refused(Why::OwnThread, error));
        }
        let may = |thread: &Thread| {
            let given = thread.runs_with.map(|(permission, _)| permission);
            given.unwrap_or(thread.desk.setup.permission)
        };
        // One that is gone may do nothing any more.
        let its_own = model.threads.get(&from).map(may);
        // What waits goes out with the permission that is chosen by then.
        let theirs = match thread.allowed_always {
            true => Permission::Full,
            false => thread.desk.setup.permission.max(may(thread)),
        };
        if its_own.is_none_or(|own| own < theirs) {
            let error = format!(
                "{name} may do more without asking than thread {}, whose agent wants to write to \
                 it. Only the user can.",
                from.0
            );
            return Some(refused(Why::MorePermission, error));
        }
    }
    // Signed, it would be none.
    let (command, _) = command_in(letter.text.trim_start());
    if letter.from != Asker::User && command.starts_with(SKILLS) {
        let error = "An agent cannot use a skill in another thread.";
        return Some(refused(Why::IsCommand, error));
    }
    let waits = match closed(thread) {
        Some(Closed::Archived) => {
            return Some(refused(Why::Archived, format!("{name} is archived.")));
        }
        Some(Closed::Approval) => "for the user to allow something",
        Some(Closed::Answer) => "for the user's answer to a question",
        None => return not_sent(model, id, &letter.text),
    };
    let error = format!("{name} waits {waits}. That is answered in the app.");
    Some(refused(Why::NeedsUser, error))
}

/// Why this is no message.
fn not_sent(model: &Model, id: ThreadId, text: &str) -> Option<Refusal> {
    let draft = written(text.to_owned());
    // An extension may call one as it likes, up to a space: as a path too.
    let name = text.trim_start().split(' ').next().unwrap_or_default();
    let is_known =
        |name: &str| !name.starts_with(SKILLS) && commands::find(model, id, name).is_some();
    let is_command = steering::is_command(&draft) || name.strip_prefix('/').is_some_and(is_known);
    if is_command {
        let error = "A message that begins with / is a command, and only skills \
                     (/skill:name) can be sent this way. Type it in the app.";
        return Some(refused(Why::IsCommand, error));
    }
    let error = match commands::refusal_of(model, id, &draft)? {
        NotSent::Unfinished => "There is no skill called so.".into(),
        NotSent::For(why) => why,
    };
    Some(refused(Why::IsCommand, error.as_str()))
}

/// Where a message went that was just sent, when `steered` were on their way
/// into the turn before it.
pub(crate) fn went(model: &Model, id: ThreadId, steered: usize) -> Went {
    match model.threads.get(&id) {
        Some(thread) if thread.steered.len() > steered => Went::Steer,
        Some(thread) if thread.queue.is_empty() => Went::Now,
        Some(thread) if thread.is_at_limit() => Went::AtLimit,
        // It only is to come after what another program may have added.
        Some(thread) if thread.abreast == Abreast::Asked && thread.queue.len() == 1 => Went::Now,
        Some(_) => Went::Queue,
        None => Went::Now,
    }
}

/// How many messages are on their way into the turn of the thread.
pub(crate) fn steered(model: &Model, id: ThreadId) -> usize {
    model.threads.get(&id).map_or(0, |of| of.steered.len())
}

/// Nothing goes on in the thread itself, and nothing waits to be sent, but for
/// the user to let it cost more.
fn is_at_rest(thread: &Thread) -> bool {
    !thread.status.in_turn()
        && (thread.queue.is_empty() || thread.is_at_limit())
        && thread.steered.is_empty()
        && !thread.stopping
}

/// Whether the subagents of a thread at rest have it go on, by the rule its
/// news go by: one that failed is told of as it is.
fn goes_on(model: &Model, now: Millis, thread: &Thread) -> Busy {
    if thread.status.failed() {
        return Busy::No;
    }
    model.goes_on_after(thread.id, now)
}

/// Whether who waits for the thread is still to wait: not once it is at rest,
/// needs the user, or is gone.
pub(crate) fn keeps_waiting(model: &Model, now: Millis, id: ThreadId) -> Busy {
    match model.threads.get(&id) {
        Some(thread) if thread.status.awaits_user() => Busy::No,
        Some(thread) if is_at_rest(thread) => goes_on(model, now, thread),
        Some(_) => Busy::Working,
        None => Busy::No,
    }
}

/// The thread as it is told of.
pub(crate) fn line(model: &Model, time: Time, id: ThreadId) -> Option<Line> {
    let Time { epoch, now } = time;
    let thread = model.threads.get(&id)?;
    let project = model.project(thread.desk.project);
    let setup = &thread.desk.setup;
    let on_its_way = thread.steered.iter().filter(|of| !of.taken_back);
    let state = match thread.status {
        Status::AwaitsApproval => State::NeedsApproval,
        Status::AwaitsAnswer => State::NeedsAnswer,
        Status::Running => State::Running,
        _ if is_at_rest(thread) => match goes_on(model, now, thread) {
            Busy::No => State::Idle,
            Busy::Working | Busy::Until(_) => State::Subagents,
        },
        _ => State::Waiting,
    };
    let doing = match state {
        State::Subagents => "Waiting for its subagents",
        State::Waiting if thread.is_read() => "Reading what was said before",
        State::Waiting if thread.can_go_on() => "Waiting for its subagents",
        State::Waiting => "Waiting for its agent",
        _ => thread.doing.as_str(),
    };
    let since = thread.turn_began.filter(|_| state == State::Running);
    Some(Line {
        id: id.0,
        title: thread.title.to_string(),
        state,
        outcome: outcome(thread).filter(|_| state == State::Idle),
        doing: doing.to_owned(),
        since: (epoch + since.unwrap_or(thread.changed_at)) / 1_000,
        unread: matches!(thread.status, Status::Done | Status::Failed { seen: false }),
        queued: on_its_way.count() + thread.queue.len(),
        subagents: subagents::counts(model, id).1,
        archived: thread.archived,
        settled: aside::shelf_of(model, id) == Some(Shelf::Settled),
        snoozed_until: aside::snoozed_until(model, id).map(|until| until / 1_000),
        muted: thread.muted,
        project: project.map(|of| of.name.to_string()).unwrap_or_default(),
        folder: project.map(|of| of.folder.to_string()).unwrap_or_default(),
        agent: setup.agent,
        profile: model.profile_of(thread).map(|of| of.name.to_string()),
        model: setup.model.to_string(),
        effort: setup.effort,
        permission: setup.permission,
    })
}

/// How the last turn ended, as far as the app knows.
fn outcome(thread: &Thread) -> Option<Ended> {
    match thread.status {
        Status::Done => return Some(Ended::Finished),
        Status::Failed { .. } => return Some(Ended::Failed),
        _ => {}
    }
    let mut entries = thread.conversation.iter().rev();
    entries.find_map(|(_, entry)| match &entry.kind {
        EntryKind::TurnEnd { outcome, .. } => Some(match outcome {
            TurnOutcome::Finished => Ended::Finished,
            TurnOutcome::Stopped => Ended::Stopped,
            TurnOutcome::Failed(_) => Ended::Failed,
        }),
        _ => None,
    })
}

/// The same with what its agent said last.
pub(crate) fn one(model: &Model, time: Time, id: ThreadId) -> Option<One> {
    let mut entries = model.threads.get(&id)?.conversation.iter().rev();
    let said = entries.find_map(|(_, entry)| match &entry.kind {
        EntryKind::Assistant { text, .. } if !text.trim().is_empty() => Some(text.trim()),
        _ => None,
    });
    Some(One {
        thread: line(model, time, id)?,
        said: said.map(|said| match said.char_indices().nth(MOST_SAID) {
            Some((at, _)) => format!("{}\u{2026}", &said[..at]),
            None => said.to_owned(),
        }),
    })
}

/// The user's threads by project, and in each as the sidebar has them; where
/// `all` are asked for, the archived ones too. What is out of the way comes
/// after the others.
pub(crate) fn list(model: &Model, time: Time, all: bool) -> Vec<Line> {
    let wanted = |of: &&Thread| of.parent.is_none() && (all || !of.archived);
    let mut threads: Vec<&Thread> = model.threads.values().filter(wanted).collect();
    let project = |thread: &Thread| {
        let mut projects = model.projects.iter();
        projects.position(|of| of.id == thread.desk.project)
    };
    let shelf = |thread: &Thread| aside::shelf_of(model, thread.id);
    threads.sort_by_key(|of| (shelf(of), project(of), Group::of(of.status), of.id));
    let lines = threads.iter().map(|thread| line(model, time, thread.id));
    lines.flatten().collect()
}

/// How the app is.
pub(crate) fn whole(model: &Model) -> Whole {
    // What is out of the way may be at work all the same.
    let own = || select::own(model);
    Whole {
        threads: own().count(),
        running: own().filter(|of| of.status == Status::Running).count(),
        needs_user: own().filter(|of| of.status.awaits_user()).count(),
        window: !super::background::windows(model).is_empty(),
    }
}
