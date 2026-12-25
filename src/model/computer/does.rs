//! What the user does on a phone, as it goes to the computer: each update that is
//! the computer's to do too is noted as an [`Act`], which is on its way until the
//! computer says what came of it. It is kept and told again until then, so a phone
//! without a network, or an app that was ended, loses nothing.
//!
//! The copy shows it as done meanwhile. As the computer tells something else of
//! that thread, what is on its way is done once more on top
//! ([`Model::make_anew`]). But one that the computer may have done already is part of
//! what it tells: that waits then until it says so.

mod again;
mod came;
mod folder;

pub(crate) use folder::adds_folder;

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::{OWN_THREADS, Order};
use crate::agent::RequestId;
use crate::model::aim::Aim;
use crate::model::aside::Message as AsideMessage;
use crate::model::steering::Way;
use crate::model::thread::{Draft, Queued};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Effect, EntryId, Millis, Model, Reach, ThreadId};
use crate::readable::Readable;
use crate::remote::wire::{Act, ToComputer};

/// How often a file is put on the computer before that is given up.
const TRIES: u8 = 3;
/// How many files of the computer's are known at the most.
const MOST_THEIRS: usize = 200;

#[derive(Debug, Default)]
pub(super) struct State {
    /// In the order they were done.
    pub(super) acts: Vec<OnItsWay>,
    /// The last number that was given, for an act or a file.
    last: u64,
    /// The file that is being put there: its own number, that of the act it is
    /// of, and which of its files it is.
    puts: Option<(u64, u64, usize)>,
    /// Why the last act in a thread was not done.
    pub(super) refused: BTreeMap<ThreadId, SharedString>,
    /// What is on its way is done on the copy once more: it is no other act.
    again: bool,
    /// Files that messages of the computer's had: they are there and not here,
    /// and may be sent once more.
    pub(super) theirs: Vec<String>,
}

/// Something the user did that the computer did not answer yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct OnItsWay {
    number: u64,
    /// The run of the computer's app that the user saw.
    run: u64,
    /// Without its files, which are told as they are there.
    act: Act,
    #[serde(default)]
    files: Vec<File>,
    /// The number here of the thread it begins.
    #[serde(default)]
    begins: Option<u32>,
    /// It was told at least once: the computer may have done it.
    #[serde(default)]
    tried: bool,
    /// It was told on the line that is there.
    #[serde(skip)]
    told: bool,
    #[serde(skip)]
    tries: u8,
    /// Where it shows, of a message: as an entry, or among those that wait.
    #[serde(skip)]
    entry: Option<EntryId>,
    #[serde(skip)]
    queued: Option<u32>,
    /// The thread that is to work in the folder it adds.
    #[serde(skip)]
    works_there: Option<ThreadId>,
}

impl Readable for OnItsWay {
    const NEEDS: &'static [&'static str] = &["number", "run", "act", "files", "begins"];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct File {
    here: String,
    /// Where it is on the computer, once it is.
    there: Option<String>,
}

/// What becomes of something the user does.
#[derive(Debug)]
pub(in crate::model) enum Goes {
    /// It is this app's own: all of it on a computer, and on a phone what it does
    /// with a thread of its own. Messages are noted as they are sent.
    Here,
    /// The computer is to do it too.
    There(Act),
    /// The thread is to run with what was chosen, on the computer too.
    SetUp(ThreadId),
    /// The thread, which is only here, goes for good.
    Away(ThreadId),
    /// It is done.
    Nowhere,
}

impl Act {
    /// The thread it is for; 0 where it is for none that is there.
    fn thread(&self) -> ThreadId {
        ThreadId(match self {
            Self::Start { .. } | Self::AddFolder { .. } | Self::Unknown => 0,
            Act::Send { thread, .. }
            | Self::Stop { thread }
            | Self::Decide { thread, .. }
            | Self::Reply { thread, .. }
            | Self::Unqueue { thread, .. }
            | Self::SteerQueued { thread, .. }
            | Self::TakeBack { thread, .. }
            | Self::TypedAgain { thread, .. }
            | Self::SetUp { thread, .. }
            | Self::PutLimitAway { thread }
            | Self::Archive { thread }
            | Self::Settle { thread }
            | Self::Snooze { thread, .. }
            | Self::BringBack { thread }
            | Self::Mute { thread, .. }
            | Self::ReadAgain { thread } => *thread,
        })
    }
}

impl OnItsWay {
    fn thread(&self) -> ThreadId {
        self.begins.map_or_else(|| self.act.thread(), ThreadId)
    }

    /// The thread it is for, which began here, has the number `id` there.
    fn is_for(&mut self, id: ThreadId) {
        match &mut self.act {
            Act::Send { thread, .. }
            | Act::Stop { thread }
            | Act::SetUp { thread, .. }
            | Act::PutLimitAway { thread }
            | Act::Archive { thread }
            | Act::Settle { thread }
            | Act::Snooze { thread, .. }
            | Act::BringBack { thread }
            | Act::Mute { thread, .. }
            | Act::ReadAgain { thread } => *thread = id.0,
            // Nothing is asked in one before it is there.
            Act::Start { .. }
            | Act::Decide { .. }
            | Act::Reply { .. }
            | Act::Unqueue { .. }
            | Act::SteerQueued { .. }
            | Act::TakeBack { .. }
            | Act::TypedAgain { .. }
            | Act::AddFolder { .. }
            | Act::Unknown => {}
        }
    }

    /// The message of the user's, or the answer.
    pub(super) fn text(&self) -> Option<&str> {
        match &self.act {
            Act::Send { text, .. } | Act::Start { text, .. } | Act::Reply { text, .. } => {
                Some(text)
            }
            _ => None,
        }
    }

    fn is_message(&self) -> bool {
        matches!(self.act, Act::Send { .. } | Act::Start { .. })
    }

    /// Whether it waits for what was done in the thread before. What the agent
    /// waits for does not: a picture may be on its way for minutes.
    fn waits(&self) -> bool {
        !matches!(
            self.act,
            Act::Stop { .. } | Act::Decide { .. } | Act::Reply { .. }
        )
    }

    /// As it goes over the line.
    fn whole(&self) -> Act {
        let mut act = self.act.clone();
        if let Act::Send { files, .. } | Act::Start { files, .. } = &mut act {
            files.extend(self.files.iter().filter_map(|file| file.there.clone()));
        }
        act
    }

    /// The message as it is typed again.
    fn draft(&self) -> Draft {
        let files = self.files.iter().map(|file| file.here.clone().into());
        Draft {
            text: self.text().unwrap_or_default().to_owned(),
            files: files.collect(),
            ..Draft::default()
        }
    }
}

impl State {
    pub(super) fn restore(&mut self, acts: Vec<OnItsWay>, theirs: Vec<String>) {
        self.last = acts.iter().map(|act| act.number).max().unwrap_or_default();
        self.acts = acts;
        self.theirs = theirs;
    }

    /// The line is gone, or another one is there: all is to be told again.
    pub(super) fn starts_over(&mut self) {
        self.puts = None;
        for act in &mut self.acts {
            // What could not be put as the line went is no refusal.
            (act.told, act.tries) = (false, 0);
        }
    }

    pub(super) fn knows_file(&mut self, file: &str) {
        if !self.theirs.iter().any(|known| known == file) {
            if self.theirs.len() == MOST_THEIRS {
                self.theirs.remove(0);
            }
            self.theirs.push(file.to_owned());
        }
    }

    pub(super) fn has(&self, id: ThreadId) -> bool {
        self.acts.iter().any(|act| act.thread() == id)
    }

    /// Whether the computer may have done something in the thread that it did not
    /// answer yet.
    pub(super) fn may_be_done(&self, id: ThreadId) -> bool {
        let mut acts = self.acts.iter();
        acts.any(|act| act.tried && act.thread() == id)
    }

    /// Tells the computer all that can be told by now. The files of a message
    /// are put there first, one after the other.
    pub(super) fn tell(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        for at in 0..self.acts.len() {
            let (before, act) = self.acts.split_at_mut(at);
            let act = &mut act[0];
            let id = act.thread();
            let is_begun = matches!(act.act, Act::Start { .. }) || id.0 < OWN_THREADS;
            let is_next = |of: &OnItsWay| of.told || of.thread() != id;
            if act.told || !is_begun || (act.waits() && !before.iter().all(is_next)) {
                continue;
            }
            if let Some(file) = act.files.iter().position(|file| file.there.is_none()) {
                if self.puts.is_none() {
                    self.last += 1;
                    self.puts = Some((self.last, act.number, file));
                    let here = act.files[file].here.clone();
                    effects.push(Order::Put(self.last, here).into());
                }
                continue;
            }
            (act.told, act.tried) = (true, true);
            let does = ToComputer::Do {
                number: act.number,
                run: act.run,
                what: act.whole(),
            };
            effects.push(Order::Tell(does).into());
        }
        effects
    }
}

/// What becomes of `message`, before the copy is changed by it.
pub(in crate::model) fn goes(model: &mut Model, now: Millis, message: &ThreadMessage) -> Goes {
    let Some(of) = &model.computer else {
        return Goes::Here;
    };
    if of.does.again {
        return Goes::Here;
    }
    let is_own = |id: ThreadId| id.0 >= OWN_THREADS;
    match *message {
        ThreadMessage::Archived(id) => {
            if is_own(id) {
                model.take_back_messages(now, id);
            }
            if is_only_here(model, id) {
                return Goes::Away(id);
            }
            model.nothing_waits(id, true);
            Goes::There(Act::Archive { thread: id.0 })
        }
        ThreadMessage::Stopped(id) => {
            let took_back = model.take_back_messages(now, id);
            let runs = model.threads.get(&id).is_some_and(|of| of.status.in_turn());
            match (runs, took_back) {
                (true, _) if !is_only_here(model, id) => {
                    model.nothing_waits(id, false);
                    Goes::There(Act::Stop { thread: id.0 })
                }
                (_, true) => Goes::Nowhere,
                _ => Goes::Here,
            }
        }
        // One that is only here so far has no number there.
        ThreadMessage::Unqueued(id, message) | ThreadMessage::TakenBack(id, message)
            if is_own(id) || message >= OWN_THREADS =>
        {
            model.drop_message(now, id, message);
            Goes::Nowhere
        }
        ThreadMessage::QueuedSteered(id, message) if is_own(id) || message >= OWN_THREADS => {
            Goes::Nowhere
        }
        ThreadMessage::ProfileChosen(id, _)
        | ThreadMessage::ModelChosen(id, _)
        | ThreadMessage::AgentChosen(id, ..)
        | ThreadMessage::EffortChosen(id, _)
        | ThreadMessage::PermissionChosen(id, _)
        | ThreadMessage::LimitsChosen(id, _)
            if !is_only_here(model, id) =>
        {
            Goes::SetUp(id)
        }
        ThreadMessage::Unqueued(id, message) => Goes::There(Act::Unqueue {
            thread: id.0,
            message,
        }),
        ThreadMessage::QueuedSteered(id, message) => Goes::There(Act::SteerQueued {
            thread: id.0,
            message,
        }),
        ThreadMessage::TakenBack(id, message) => Goes::There(Act::TakeBack {
            thread: id.0,
            message,
        }),
        ThreadMessage::Decided {
            thread,
            request,
            decision,
        } => Goes::There(Act::Decide {
            thread: thread.0,
            request: request.0,
            decision: decision.into(),
        }),
        ThreadMessage::Replied {
            thread,
            request,
            ref text,
        } => Goes::There(Act::Reply {
            thread: thread.0,
            request: request.0,
            text: text.to_string(),
        }),
        ThreadMessage::LimitPutAway(id) if !is_only_here(model, id) => {
            Goes::There(Act::PutLimitAway { thread: id.0 })
        }
        ThreadMessage::ReadAgain(id) => Goes::There(Act::ReadAgain { thread: id.0 }),
        ThreadMessage::Muted(id, muted) if !is_only_here(model, id) => Goes::There(Act::Mute {
            thread: id.0,
            muted,
        }),
        _ => Goes::Here,
    }
}

/// Whether the computer knows nothing of the thread, and nothing is on its way
/// that begins it there.
fn is_only_here(model: &Model, id: ThreadId) -> bool {
    let of = model.computer.as_ref();
    id.0 >= OWN_THREADS && !of.is_some_and(|of| of.does.has(id))
}

/// The same of what puts a thread out of the way.
pub(in crate::model) fn goes_aside(model: &Model, message: &AsideMessage) -> Goes {
    let of = model.computer.as_ref();
    if of.is_none_or(|of| of.does.again) {
        return Goes::Here;
    }
    let (id, act) = match *message {
        AsideMessage::Settled(id, _) => (id, Act::Settle { thread: id.0 }),
        AsideMessage::Snoozed(id, until, _) => {
            // By the computer's clock.
            let until = until + of.and_then(|of| of.ahead).unwrap_or_default();
            let thread = id.0;
            (id, Act::Snooze { thread, until })
        }
        AsideMessage::BroughtBack(id) => (id, Act::BringBack { thread: id.0 }),
        _ => return Goes::Here,
    };
    match is_only_here(model, id) {
        true => Goes::Here,
        false => Goes::There(act),
    }
}

/// A message that is about to be sent, and how much there was before it.
pub(in crate::model) struct Says {
    act: Act,
    files: Vec<File>,
    begins: Option<u32>,
    length: usize,
}

impl Model {
    /// The copy was changed by something that goes there, or was not.
    pub(in crate::model) fn went(&mut self, now: Millis, goes: Goes, reach: Reach) {
        if reach == Reach::Nothing {
            return;
        }
        let act = match goes {
            Goes::Here | Goes::Nowhere => return,
            Goes::Away(id) => {
                self.threads.remove(&id);
                return;
            }
            Goes::There(act) => act,
            Goes::SetUp(id) => {
                let Some(setup) = self
                    .desk(id)
                    .map(|desk| super::takes::wire_setup(&desk.setup))
                else {
                    return;
                };
                Act::SetUp {
                    thread: id.0,
                    setup,
                }
            }
        };
        self.is_on_its_way(now, act, Vec::new(), None);
    }

    fn is_on_its_way(&mut self, now: Millis, act: Act, files: Vec<File>, begins: Option<u32>) {
        let Some(of) = &mut self.computer else {
            return;
        };
        let does = &mut of.does;
        // By the clock, so that none comes twice, not even after a restart.
        does.last = (does.last + 1).max((of.epoch + now).unsigned_abs() * 1_000);
        let run = of.shows.get(&act.thread()).copied();
        let act = OnItsWay {
            number: does.last,
            run: run.unwrap_or(of.run),
            act,
            files,
            begins,
            tried: false,
            told: false,
            tries: 0,
            entry: None,
            queued: None,
            works_there: None,
        };
        let id = act.thread();
        // That is not of the user's doing.
        if !matches!(act.act, Act::TypedAgain { .. }) {
            does.refused.remove(&id);
        }
        // Only the last choice counts.
        let is_choice = |act: &OnItsWay| matches!(act.act, Act::SetUp { .. });
        if is_choice(&act) {
            does.acts
                .retain(|of| of.tried || !is_choice(of) || of.thread() != id);
        }
        does.acts.push(act);
        of.unkept = true;
        // Nothing that the computer looks for runs here.
        if let Some(thread) = self.threads.get_mut(&id) {
            thread.abreast = crate::model::thread::Abreast::Yes;
        }
    }

    /// What a message is to the computer, which is about to be sent here.
    pub(in crate::model) fn says(
        &self,
        id: ThreadId,
        draft: &Draft,
        way: Way,
        aim: Aim,
    ) -> Option<Says> {
        let of = self.computer.as_ref().filter(|of| !of.does.again)?;
        let thread = self.threads.get(&id)?;
        let text = draft.message().to_string();
        let mut begins = (id.0 >= OWN_THREADS).then_some(id.0);
        let act = match aim {
            Aim::Answer(RequestId(request)) => Act::Reply {
                thread: id.0,
                request,
                text,
            },
            Aim::Message if begins.is_some() && !of.does.has(id) => Act::Start {
                project: thread.desk.project.0,
                setup: super::takes::wire_setup(&thread.desk.setup),
                text,
                files: Vec::new(),
            },
            Aim::Message => {
                begins = None;
                Act::Send {
                    thread: id.0,
                    text,
                    files: Vec::new(),
                    other_way: way == Way::Other,
                }
            }
        };
        // Those of an answer stay for the next message.
        let files = draft.files.iter().filter(|_| aim == Aim::Message);
        let files = files.map(|file| {
            let here = file.to_string();
            let there = of.does.theirs.contains(&here).then(|| here.clone());
            File { here, there }
        });
        Some(Says {
            act,
            files: files.collect(),
            begins,
            length: thread.conversation.len(),
        })
    }

    /// It was sent here.
    pub(in crate::model) fn said(&mut self, now: Millis, id: ThreadId, says: Option<Says>) {
        let Some(Says {
            act,
            files,
            begins,
            length,
        }) = says
        else {
            return;
        };
        self.is_on_its_way(now, act, files, begins);
        let shows = self.shows_since(id, length);
        if let Some(act) = self.last_act() {
            (act.entry, act.queued) = shows;
        }
    }

    fn last_act(&mut self) -> Option<&mut OnItsWay> {
        self.computer.as_mut()?.does.acts.last_mut()
    }

    /// Where a message shows that was just sent, as there were `length` entries.
    fn shows_since(&self, id: ThreadId, length: usize) -> (Option<EntryId>, Option<u32>) {
        let Some(thread) = self.threads.get(&id) else {
            return (None, None);
        };
        let entry = thread.conversation.last().map(|(id, _)| id);
        let entry = entry.filter(|_| thread.conversation.len() > length);
        let waits = thread.steered.iter().map(|of| &of.message);
        let mut waits = waits.chain(&thread.queue).map(|message| message.id);
        let queued = waits.find(|number| *number == thread.next_queued);
        (entry, queued.filter(|_| entry.is_none()))
    }

    /// The user stopped the thread before its messages left the phone: they are
    /// typed again. Whether there were any.
    fn take_back_messages(&mut self, now: Millis, id: ThreadId) -> bool {
        let Some(of) = &mut self.computer else {
            return false;
        };
        let is = |act: &mut OnItsWay| act.is_message() && !act.tried && act.thread() == id;
        let taken: Vec<_> = of.does.acts.extract_if(.., is).collect();
        if taken.is_empty() {
            return false;
        }
        if taken.iter().any(|act| act.begins.is_some()) {
            // It does not begin there: nothing else can be done with it either.
            of.does.acts.retain(|act| act.thread() != id);
        }
        of.unkept = true;
        // Their files are of no act any more.
        of.does.puts = None;
        self.make_anew(now, id, true);
        self.type_again(id, &taken);
        true
    }

    /// What the user wrote is back in the message box, before what is there.
    fn type_again(&mut self, id: ThreadId, acts: &[OnItsWay]) {
        if let Some(desk) = self.desk_mut(id) {
            let typed = std::mem::take(&mut desk.draft);
            desk.draft = Draft::join(acts.iter().map(OnItsWay::draft), typed);
        }
    }

    /// The turn is to stop: what waits on the computer comes back from there, if it
    /// did not go out meanwhile. The agent is waited for to tell of what is on its
    /// way into the turn, but not twice, nor where all `ends`.
    fn nothing_waits(&mut self, id: ThreadId, ends: bool) {
        if let Some(thread) = self.threads.get_mut(&id) {
            thread.queue.clear();
            if ends || thread.stopping {
                thread.steered.clear();
            }
        }
    }

    /// The computer does not send these any more, which were written here: they
    /// are typed again, once. What the last run kept of it may be old.
    pub(super) fn types_returned(
        &mut self,
        now: Millis,
        id: ThreadId,
        mut returned: Vec<Queued>,
    ) -> Vec<Effect> {
        let Some(of) = self.computer.as_mut().filter(|of| of.is_told) else {
            return Vec::new();
        };
        for act in &of.does.acts {
            if let Act::TypedAgain { thread, messages } = &act.act
                && *thread == id.0
            {
                returned.retain(|of| !messages.contains(&of.id));
            }
        }
        if returned.is_empty() {
            return Vec::new();
        }
        for file in returned.iter().flat_map(|of| &of.draft.files) {
            of.does.knows_file(file);
        }
        let (thread, messages) = (id.0, returned.iter().map(|of| of.id).collect());
        if let Some(desk) = self.desk_mut(id) {
            let typed = std::mem::take(&mut desk.draft);
            desk.draft = Draft::join(returned.into_iter().map(|of| of.draft), typed);
        }
        let act = Act::TypedAgain { thread, messages };
        self.is_on_its_way(now, act, Vec::new(), None);
        vec![Effect::SaveWork]
    }

    /// The message that shows under this number is not to be sent, if it did not
    /// leave the phone yet.
    fn drop_message(&mut self, now: Millis, id: ThreadId, number: u32) {
        if let Some(of) = &mut self.computer {
            let is =
                |act: &OnItsWay| !act.tried && act.queued == Some(number) && act.thread() == id;
            of.does.acts.retain(|act| !is(act));
            of.does.puts = None;
            of.unkept = true;
            self.make_anew(now, id, true);
        }
    }
}

// Selects.

/// How many acts the computer did not answer yet.
pub(crate) fn on_its_way(model: &Model) -> usize {
    let of = model.computer.as_ref();
    of.map_or(0, |of| of.does.acts.len())
}

/// A message that the computer does not have yet, as far as is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub(crate) number: u64,
    pub(crate) says: SharedString,
    /// Where it shows: in the conversation, or by its number among those that
    /// wait or are on their way into the turn.
    pub(crate) entry: Option<EntryId>,
    pub(crate) queued: Option<u32>,
}

/// The messages of the thread that are on their way.
pub(crate) fn waiting(model: &Model, id: ThreadId) -> Vec<Waiting> {
    let acts = model.computer.iter().flat_map(|of| &of.does.acts);
    let messages = acts.filter(|act| act.is_message() && act.thread() == id);
    messages
        .map(|act| Waiting {
            number: act.number,
            says: act.text().unwrap_or_default().to_owned().into(),
            entry: act.entry,
            queued: act.queued,
        })
        .collect()
}

/// Whether that is so of the message that shows as this entry.
pub(crate) fn is_sending(model: &Model, id: ThreadId, entry: EntryId) -> bool {
    let sending = waiting(model, id);
    sending.iter().any(|act| act.entry == Some(entry))
}

/// Why the last thing the user did in the thread was not done, until they read
/// it or do another.
pub(crate) fn refused(model: &Model, id: ThreadId) -> Option<SharedString> {
    model.computer.as_ref()?.does.refused.get(&id).cloned()
}
