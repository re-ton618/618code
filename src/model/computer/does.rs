//! What the user does on a phone, as it goes to the computer: each update that is
//! the computer's to do too is noted as an [`Act`], which is on its way until the
//! computer says what came of it. It is kept and told again until then, so a phone
//! without a network, or an app that was ended, loses nothing.
//!
//! The copy shows it as done meanwhile. As the computer tells something else of
//! that thread, what is on its way is done once more on top
//! ([`Model::make_anew`]). But one that the computer may have done already is part of
//! what it tells: that waits then until it says so.

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::{OWN_THREADS, Order};
use crate::agent::RequestId;
use crate::model::aim::Aim;
use crate::model::aside::{self, Message as AsideMessage};
use crate::model::conversation::Conversation;
use crate::model::steering::Way;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::thread::{Draft, Known, Setup, Status, Thread};
use crate::model::threads::{self, Message as ThreadMessage};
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

impl OnItsWay {
    fn thread(&self) -> ThreadId {
        ThreadId(self.begins.unwrap_or(match &self.act {
            Act::Start { .. } => 0,
            Act::Send { thread, .. }
            | Act::Stop { thread }
            | Act::Decide { thread, .. }
            | Act::Reply { thread, .. }
            | Act::Unqueue { thread, .. }
            | Act::SteerQueued { thread, .. }
            | Act::TakeBack { thread, .. }
            | Act::SetUp { thread, .. }
            | Act::PutLimitAway { thread }
            | Act::Archive { thread }
            | Act::Settle { thread }
            | Act::Snooze { thread, .. }
            | Act::BringBack { thread }
            | Act::Mute { thread, .. }
            | Act::ReadAgain { thread } => *thread,
        }))
    }

    /// The thread it is for has the number `id` there. What is said to one that
    /// just began is no more than messages.
    fn is_for(&mut self, id: ThreadId) {
        if let Act::Send { thread, .. } = &mut self.act {
            *thread = id.0;
        }
    }

    /// The message of the user's, or the answer.
    fn text(&self) -> Option<&str> {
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
        ThreadMessage::Archived(id) if is_own(id) => {
            model.take_back_messages(now, id);
            Goes::Away(id)
        }
        ThreadMessage::Stopped(id) => {
            let took_back = model.take_back_messages(now, id);
            let runs = model.threads.get(&id).is_some_and(|of| of.status.in_turn());
            match (runs, took_back) {
                (true, _) if !is_own(id) => Goes::There(Act::Stop { thread: id.0 }),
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
            if !is_own(id) =>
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
        ThreadMessage::LimitPutAway(id) => Goes::There(Act::PutLimitAway { thread: id.0 }),
        ThreadMessage::ReadAgain(id) => Goes::There(Act::ReadAgain { thread: id.0 }),
        ThreadMessage::Archived(id) => Goes::There(Act::Archive { thread: id.0 }),
        ThreadMessage::Muted(id, muted) if !is_own(id) => Goes::There(Act::Mute {
            thread: id.0,
            muted,
        }),
        _ => Goes::Here,
    }
}

/// The same of what puts a thread out of the way.
pub(in crate::model) fn goes_aside(model: &Model, message: &AsideMessage) -> Goes {
    let of = model.computer.as_ref();
    if of.is_none_or(|of| of.does.again) {
        return Goes::Here;
    }
    let act = match *message {
        AsideMessage::Settled(id, _) => Act::Settle { thread: id.0 },
        AsideMessage::Snoozed(id, until, _) => Act::Snooze {
            thread: id.0,
            until,
        },
        AsideMessage::BroughtBack(id) => Act::BringBack { thread: id.0 },
        _ => return Goes::Here,
    };
    Goes::There(act)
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
        let act = OnItsWay {
            number: does.last,
            run: of.run,
            act,
            files,
            begins,
            tried: false,
            told: false,
            tries: 0,
            entry: None,
            queued: None,
        };
        let id = act.thread();
        does.refused.remove(&id);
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

    /// Does once more on the copy what is on its way in the thread.
    pub(super) fn do_again(&mut self, now: Millis, id: ThreadId) {
        let Some(of) = &mut self.computer else {
            return;
        };
        let acts = of.does.acts.iter().enumerate();
        let acts: Vec<_> = acts
            .filter(|(_, act)| act.thread() == id)
            .map(|(at, act)| (at, act.clone()))
            .collect();
        if acts.is_empty() {
            return;
        }
        of.does.again = true;
        // How far one read, and what is typed since, is not of that.
        let kept = self.threads.get(&id);
        let kept = kept.map(|of| (of.view.scroll, of.desk.draft.clone()));
        for (at, act) in acts {
            let length = self.threads.get(&id).map(|of| of.conversation.len());
            self.do_act(now, id, &act);
            if act.is_message() {
                let shows = self.shows_since(id, length.unwrap_or_default());
                let acts = self.computer.as_mut().map(|of| &mut of.does.acts);
                if let Some(act) = acts.and_then(|acts| acts.get_mut(at)) {
                    (act.entry, act.queued) = shows;
                }
            }
        }
        if let (Some(thread), Some(kept)) = (self.threads.get_mut(&id), kept) {
            (thread.view.scroll, thread.desk.draft) = kept;
        }
        if let Some(of) = &mut self.computer {
            of.does.again = false;
        }
    }

    /// What it is for the store to do was done as the user did it.
    fn do_act(&mut self, now: Millis, id: ThreadId, act: &OnItsWay) {
        let message = match &act.act {
            Act::Start { .. } => {
                self.send(now, id, act.draft(), Way::Set, Aim::Message);
                return;
            }
            Act::Send { other_way, .. } => {
                let way = if *other_way { Way::Other } else { Way::Set };
                self.send(now, id, act.draft(), way, Aim::Message);
                return;
            }
            Act::SetUp { setup, .. } => {
                let setup: Setup = super::takes::setup(setup.clone());
                if let Some(thread) = self.threads.get_mut(&id) {
                    thread.limits_are(setup.limits);
                    thread.desk.setup = setup;
                }
                return;
            }
            Act::Settle { .. } | Act::Snooze { .. } | Act::BringBack { .. } => {
                let seen = aside::seen(self, id);
                let message = match act.act {
                    Act::Snooze { until, .. } => AsideMessage::Snoozed(id, until, seen),
                    Act::BringBack { .. } => AsideMessage::BroughtBack(id),
                    _ => AsideMessage::Settled(id, seen),
                };
                aside::update(self, now, message);
                return;
            }
            Act::Stop { .. } => ThreadMessage::Stopped(id),
            Act::Decide {
                request, decision, ..
            } => ThreadMessage::Decided {
                thread: id,
                request: RequestId(*request),
                decision: (*decision).into(),
            },
            Act::Reply { request, text, .. } => ThreadMessage::Replied {
                thread: id,
                request: RequestId(*request),
                text: text.clone().into(),
            },
            Act::Unqueue { message, .. } => ThreadMessage::Unqueued(id, *message),
            Act::SteerQueued { message, .. } => ThreadMessage::QueuedSteered(id, *message),
            Act::TakeBack { message, .. } => ThreadMessage::TakenBack(id, *message),
            Act::PutLimitAway { .. } => ThreadMessage::LimitPutAway(id),
            Act::Archive { .. } => ThreadMessage::Archived(id),
            Act::Mute { muted, .. } => ThreadMessage::Muted(id, *muted),
            Act::ReadAgain { .. } => ThreadMessage::ReadAgain(id),
        };
        threads::update(self, now, message);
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

    /// A file of a message is on the computer, or could not be put there.
    pub(super) fn file_is_put(
        &mut self,
        now: Millis,
        number: u64,
        put: Result<String, String>,
    ) -> Vec<Effect> {
        let Some(of) = &mut self.computer else {
            return Vec::new();
        };
        let Some((_, act, file)) = of.does.puts.take_if(|(of, ..)| *of == number) else {
            return Vec::new();
        };
        let mut acts = of.does.acts.iter_mut();
        let Some(of_file) = acts.find(|of| of.number == act) else {
            return Vec::new();
        };
        match put {
            Ok(there) => {
                of_file.files[file].there = Some(there);
                of.unkept = true;
            }
            Err(why) => {
                of_file.tries += 1;
                if of_file.tries >= TRIES {
                    let why = format!("A file could not be sent. {why}");
                    return self.is_done(now, act, Err(why));
                }
            }
        }
        Vec::new()
    }

    /// The computer did it, and told all that is new by it; or did not, and why.
    pub(super) fn is_done(
        &mut self,
        now: Millis,
        number: u64,
        came: Result<Option<u32>, String>,
    ) -> Vec<Effect> {
        let Some(of) = &mut self.computer else {
            return Vec::new();
        };
        let does = &mut of.does;
        let Some(at) = does.acts.iter().position(|act| act.number == number) else {
            return Vec::new();
        };
        let act = does.acts.remove(at);
        let id = act.thread();
        of.unkept = true;
        let why = match (came, act.begins) {
            (Ok(Some(begun)), Some(_)) => return self.begun_there(now, id, ThreadId(begun)),
            (Ok(_), _) => return self.make_anew(now, id, false),
            (Err(why), _) => why,
        };
        does.refused.insert(id, why.into());
        let mut refused = vec![act];
        if refused[0].begins.is_some() {
            // What was said after it has no thread to go to.
            let is = |act: &mut OnItsWay| act.thread() == id;
            refused.extend(does.acts.extract_if(.., is));
        }
        refused.retain(|act| act.text().is_some());
        // What is here of the thread may be what led to that.
        of.open_anew(id);
        let mut effects = self.make_anew(now, id, false);
        self.type_again(id, &refused);
        effects.push(Effect::SaveWork);
        effects
    }

    /// The thread that began here as `own` is `id` on the computer: its page goes
    /// over to that one, with what is typed.
    fn begun_there(&mut self, now: Millis, own: ThreadId, id: ThreadId) -> Vec<Effect> {
        let Some(mut begun) = self.threads.remove(&own) else {
            return Vec::new();
        };
        match self.threads.remove(&id) {
            Some(there) if !there.conversation.is_empty() => {
                begun.conversation = there.conversation;
            }
            _ => {}
        }
        begun.id = id;
        if let Some(of) = &mut self.computer {
            for act in &mut of.does.acts {
                if act.thread() == own {
                    act.is_for(id);
                }
            }
            of.lengths.insert(id, begun.conversation.len() as u32);
        }
        begun.known = Known::Whole;
        self.threads.insert(id, begun);
        self.recent.retain(|of| *of != id);
        for of in self.recent.iter_mut().filter(|of| **of == own) {
            *of = id;
        }
        let (old, new) = (Kind::Thread(own), Kind::Thread(id));
        let mut effects = Vec::new();
        if let Some(window) = self.windows.window_of(old) {
            effects.extend(self.arrange(window, TabMessage::Replace { old, new }));
            if self.field.of(own).focused {
                effects.push(Effect::FocusComposer(id));
            }
        }
        effects.extend(self.make_anew(now, id, false));
        effects.push(Effect::SaveWork);
        effects
    }
}

impl Thread {
    /// Nothing was said in it: what was is typed again.
    pub(super) fn is_empty_again(&mut self) {
        self.conversation = Conversation::after(&self.conversation);
        self.title = crate::model::thread::UNTITLED.into();
        (self.status, self.doing) = (Status::Idle, "No messages yet".into());
        self.known = Known::Whole;
        self.turn_began = None;
        self.queue.clear();
        self.steered.clear();
        self.began_with = None;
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
