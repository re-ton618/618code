//! What the user has done from a phone, by the same reducers as a press at the
//! desk. What is on the desk's screen stays as it is, and so does what is typed
//! there: no tab opens, and no window comes to the front.
//!
//! A phone may be behind by a second, or by a day where it had no network: what
//! an act speaks of may be gone or answered. It is refused then, in a sentence
//! for the user, and nothing is changed.

use super::super::aside::{self, Message as AsideMessage};
use super::super::projects::{self, Purpose};
use super::super::settings::ProfileId;
use super::super::steering::{self, Way};
use super::super::thread::{Desk, Draft, Known, Setup, Thread};
use super::super::threads::{self, Message, stays_with};
use super::super::{Effect, Millis, Model, ProjectId, Reach, ThreadId, commands};
use crate::agent::{Agent, Permission, RequestId, command_in};
use crate::remote::wire::{self, Act};

const ANOTHER_RUN: &str = "618code was started anew since. Look again.";
const UNKNOWN: &str = "618code on the computer is too old for this. Update it there.";
const GONE: &str = "This thread is not there any more.";
const ARCHIVED: &str = "This thread is archived.";
const NOTHING: &str = "There is nothing to send.";
const ANSWERED: &str = "This was answered already, or is not asked any more.";
const SENT: &str = "This message was sent already.";

/// The number of the thread it began or of the folder it added, if it did, and
/// what is to be done.
type Done = Result<(Option<u32>, Vec<Effect>), String>;

/// Does what the user wants, who saw `of_this_run` as they did it, or the app
/// before it was started anew.
pub(super) fn act(model: &mut Model, now: Millis, act: Act, of_this_run: bool) -> Done {
    let effects = match act {
        Act::Unknown => return Err(UNKNOWN.to_owned()),
        Act::Send {
            thread,
            text,
            files,
            other_way,
        } => {
            let id = own(model, thread)?;
            let draft = written(text, files)?;
            refuse(model, id, &draft)?;
            let way = if other_way { Way::Other } else { Way::Set };
            model.write_to(now, id, draft, way)
        }
        Act::Start {
            project,
            setup,
            text,
            files,
        } => return start(model, now, ProjectId(project), setup, written(text, files)?),
        Act::Stop { thread } => told(model, now, Message::Stopped(own(model, thread)?)),
        Act::Decide {
            thread,
            request,
            decision,
        } => {
            let id = own(model, thread)?;
            let request = asked(model, id, request, of_this_run)?;
            let message = Message::Decided {
                thread: id,
                request,
                decision: decision.into(),
            };
            answered(model, now, message)?
        }
        Act::Reply {
            thread,
            request,
            text,
        } => {
            let id = own(model, thread)?;
            let request = asked(model, id, request, of_this_run)?;
            if text.trim().is_empty() {
                return Err(NOTHING.to_owned());
            }
            let message = Message::Replied {
                thread: id,
                request,
                text: text.into(),
            };
            answered(model, now, message)?
        }
        Act::Unqueue { thread, message } => {
            let id = own(model, thread)?;
            queued(model, id, message, of_this_run)?;
            told(model, now, Message::Unqueued(id, message))
        }
        Act::SteerQueued { thread, message } => {
            let id = own(model, thread)?;
            queued(model, id, message, of_this_run)?;
            if !steering::queued_can_steer(model, id, message) {
                return Err("This cannot go into the turn that runs. It goes out after it.".into());
            }
            told(model, now, Message::QueuedSteered(id, message))
        }
        Act::TakeBack { thread, message } => {
            let id = own(model, thread)?;
            seen(of_this_run)?;
            let mut steered = model.threads[&id].steered.iter();
            if !steered.any(|of| of.message.id == message) {
                return Err("The agent has this message already.".into());
            }
            told(model, now, Message::TakenBack(id, message))
        }
        Act::TypedAgain { thread, messages } => {
            let id = known(model, thread)?;
            // Another run has other numbers, and what came back in one is typed here
            // in the next.
            if let Some(thread) = model.threads.get_mut(&id).filter(|_| of_this_run) {
                thread.returned.retain(|of| !messages.contains(&of.id));
            }
            vec![Effect::SaveWork]
        }
        Act::SetUp { thread, setup } => set_up(model, now, own(model, thread)?, setup)?,
        Act::PutLimitAway { thread } => {
            told(model, now, Message::LimitPutAway(own(model, thread)?))
        }
        // It is where they want it then.
        Act::Archive { thread } if is_archived(model, thread) => Vec::new(),
        Act::Archive { thread } => told(model, now, Message::Archived(own(model, thread)?)),
        Act::Settle { thread } => {
            let id = own(model, thread)?;
            let seen = aside::seen(model, id);
            put(model, now, AsideMessage::Settled(id, seen))
        }
        Act::Snooze { thread, until } => {
            let id = own(model, thread)?;
            let seen = aside::seen(model, id);
            put(model, now, AsideMessage::Snoozed(id, until, seen))
        }
        Act::BringBack { thread } => {
            let id = known(model, thread)?;
            put(model, now, AsideMessage::BroughtBack(id))
        }
        Act::Mute { thread, muted } => {
            let id = known(model, thread)?;
            told(model, now, Message::Muted(id, muted))
        }
        Act::AddFolder { path } => return Ok(add_folder(model, now, path)),
        Act::ReadAgain { thread } => {
            let id = known(model, thread)?;
            match model.threads[&id].known {
                Known::Lost(_) => told(model, now, Message::ReadAgain(id)),
                // It is there by now, or on its way.
                _ => Vec::new(),
            }
        }
    };
    Ok((None, effects))
}

fn told(model: &mut Model, now: Millis, message: Message) -> Vec<Effect> {
    threads::update(model, now, message).effects
}

/// The same with an answer: one in words is none to what is to be allowed.
fn answered(model: &mut Model, now: Millis, message: Message) -> Result<Vec<Effect>, String> {
    let done = threads::update(model, now, message);
    match done.reach {
        Reach::Nothing => Err(ANSWERED.to_owned()),
        _ => Ok(done.effects),
    }
}

fn put(model: &mut Model, now: Millis, message: AsideMessage) -> Vec<Effect> {
    aside::update(model, now, message).effects
}

/// The thread of this number, which is one of the user's own.
fn known(model: &Model, thread: u32) -> Result<ThreadId, String> {
    let id = ThreadId(thread);
    let is_own = |thread: &Thread| thread.parent.is_none();
    let is_there = model.threads.get(&id).is_some_and(is_own);
    is_there.then_some(id).ok_or_else(|| GONE.to_owned())
}

/// The same of one that something can be done in.
fn own(model: &Model, thread: u32) -> Result<ThreadId, String> {
    if is_archived(model, thread) {
        return Err(ARCHIVED.to_owned());
    }
    known(model, thread)
}

fn is_archived(model: &Model, thread: u32) -> bool {
    let thread = model.threads.get(&ThreadId(thread));
    thread.is_some_and(|thread| thread.archived)
}

/// Whether the user saw what is called so by now.
fn seen(of_this_run: bool) -> Result<(), String> {
    of_this_run
        .then_some(())
        .ok_or_else(|| ANOTHER_RUN.to_owned())
}

/// The number of what the thread asks, if it still does. What an earlier run of
/// the app called so was another thing.
fn asked(
    model: &Model,
    id: ThreadId,
    request: u32,
    of_this_run: bool,
) -> Result<RequestId, String> {
    seen(of_this_run)?;
    let request = RequestId(request);
    let is_asked = model.threads[&id].is_asked(request);
    is_asked
        .then_some(request)
        .ok_or_else(|| ANSWERED.to_owned())
}

fn queued(model: &Model, id: ThreadId, message: u32, of_this_run: bool) -> Result<(), String> {
    seen(of_this_run)?;
    let mut queue = model.threads[&id].queue.iter();
    let waits = queue.any(|of| of.id == message);
    waits.then_some(()).ok_or_else(|| SENT.to_owned())
}

fn written(text: String, files: Vec<String>) -> Result<Draft, String> {
    let draft = Draft {
        text,
        files: files.into_iter().map(Into::into).collect(),
        from_phone: true,
        ..Draft::default()
    };
    match draft.is_empty() {
        true => Err(NOTHING.to_owned()),
        false => Ok(draft),
    }
}

/// Refuses what is no message to the agent of the thread.
fn refuse(model: &Model, id: ThreadId, draft: &Draft) -> Result<(), String> {
    if commands::own_of(model, id, &draft.text).is_some() {
        let (name, _) = command_in(draft.text.trim_start());
        return Err(format!("/{name} is only for the app on the computer."));
    }
    match commands::refusal_of(model, id, draft) {
        Some(commands::Refusal::Unfinished) => Err("There is no skill called so.".to_owned()),
        Some(commands::Refusal::For(why)) => Err(why.to_string()),
        None => Ok(()),
    }
}

/// A thread begins with the message, and no tab shows it.
fn start(
    model: &mut Model,
    now: Millis,
    project: ProjectId,
    setup: wire::Setup,
    draft: Draft,
) -> Done {
    if model.project(project).is_none() {
        return Err("This folder is not in the list any more.".to_owned());
    }
    may(setup.agent, setup.permission)?;
    let desk = Desk {
        draft: Draft::default(),
        setup: chosen(setup),
        project,
    };
    let id = model.add_thread(desk, now);
    if let Err(why) = refuse(model, id, &draft) {
        model.threads.remove(&id);
        return Err(why);
    }
    model.recent.insert(0, id);
    Ok((Some(id.0), model.write_to(now, id, draft, Way::Set)))
}

/// The folder is in the list, whether it was before or not. That it is there was
/// looked at by who heard the act.
fn add_folder(model: &mut Model, now: Millis, path: String) -> (Option<u32>, Vec<Effect>) {
    let chosen = projects::Message::Chosen(path.clone(), Purpose::List);
    let effects = projects::update(model, now, chosen).effects;
    let mut projects = model.projects.iter();
    let added = projects.find(|project| project.folder == *path);
    (added.map(|project| project.id.0), effects)
}

/// The agents that never ask have one permission only.
fn may(agent: Agent, permission: Permission) -> Result<(), String> {
    match agent.permissions().contains(&permission) {
        true => Ok(()),
        false => Err(format!("{} does not know this permission.", agent.name())),
    }
}

/// The thread runs with this from now on.
fn set_up(
    model: &mut Model,
    now: Millis,
    id: ThreadId,
    wanted: wire::Setup,
) -> Result<Vec<Effect>, String> {
    if let Some(agent) = stays_with(model, id, wanted.agent) {
        let agent = agent.name();
        return Err(format!(
            "This thread has begun with {agent} and stays with it."
        ));
    }
    may(wanted.agent, wanted.permission)?;
    let setup = chosen(wanted);
    match model.threads[&id].desk.setup == setup {
        true => Ok(Vec::new()),
        false => Ok(model.set_up(now, id, setup).effects),
    }
}

fn chosen(of: wire::Setup) -> Setup {
    Setup {
        profile: ProfileId(of.profile),
        agent: of.agent,
        model: of.model.into(),
        effort: of.effort,
        permission: of.permission,
        limits: of.limits,
    }
}
