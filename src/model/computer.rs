//! The user's computer, on a phone: which it is, whether it is there, and what
//! the user wants done that it did not answer yet ([`crate::remote`]). The rest of
//! the model is a copy of the computer's here: how it is taken in is in
//! [`takes`], and what goes back in [`does`].
//!
//! The copy is what the documents tell and what was said, with what the user did
//! since on top: that is done by the same updates as on the computer, but no
//! [`Effect`] of them that is the computer's is carried out
//! ([`Effect::is_a_phones`]). After every update it is looked what there is to
//! tell the computer then ([`mind`]).

#[cfg(test)]
mod any_order;
pub(super) mod does;
mod takes;
#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::conversation::{CallState, EntryKind};
use super::tabs::Kind;
use super::thread::Known;
use super::{
    Effect, EntryId, Millis, Model, Outcome, Reach, ThreadId, WindowId, chat, select, settings,
};
use crate::readable::{List, Readable};
use crate::remote::docs::{Docs, Fields};
use crate::remote::link::Way;
use crate::remote::pairing::{Code, Computer, Key, Place};
use crate::remote::told;
use crate::remote::wire::{Entry, Has, Notice, SPEAKS, ToComputer, ToPhone};
use does::OnItsWay;

/// The threads that are only on this phone have numbers from here on: one that
/// begins has the computer's once its first message is there.
pub(crate) const OWN_THREADS: u32 = 1 << 31;

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The one this phone is paired with. Kept.
    pub(crate) paired: Option<Computer>,
    pub(crate) line: Line,
    /// The version of its app, empty until it told.
    pub(crate) version: SharedString,
    /// It is being paired, or why the last try came to nothing.
    pub(crate) pairing: Pairing,
    /// When this app started, by the clock of the computer: all that it tells is in
    /// that.
    epoch: Millis,
    /// How far that clock is ahead of this phone's; none before the computer told in
    /// this run, and it is taken for the same.
    ahead: Option<Millis>,
    /// How far its app understands this one.
    speaks: Option<u32>,
    /// The run of its app that the copy is of.
    run: u64,
    /// The documents as it told them last, and those of a line that begins,
    /// until all of them were told.
    docs: Docs,
    begins: Option<Begins>,
    /// They were told since the line is there.
    is_told: bool,
    /// What is had of what was said in the threads.
    said: BTreeMap<ThreadId, Told>,
    /// The run that each shows: one may be behind for as long as something is on
    /// its way in it.
    shows: BTreeMap<ThreadId, u64>,
    /// How many entries each has on the computer, where that is known.
    lengths: BTreeMap<ThreadId, u32>,
    /// The last line of each agent.
    says: BTreeMap<ThreadId, SharedString>,
    left_out: BTreeMap<(ThreadId, EntryId), Left>,
    /// The thread that more of was asked for, before what is had.
    earlier: Option<ThreadId>,
    does: does::State,
    /// What the computer knows of this phone, since the line is there: its
    /// name, what the user looks at, and which thread it is to tell of.
    greeted: bool,
    looks: Option<(Option<ThreadId>, bool)>,
    open: Option<ThreadId>,
    /// Something of [`Kept`], or of the documents, is another by now.
    unkept: bool,
    is_new: bool,
}

/// What was told so far on a line that begins, and by which run.
#[derive(Debug, Default)]
struct Begins {
    run: u64,
    docs: Docs,
}

/// Up to where a conversation is had.
#[derive(Debug, Clone, Copy)]
struct Told {
    run: u64,
    changes: u64,
}

/// Whether the computer is there.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Line {
    /// It is looked for.
    #[default]
    Looking,
    There(Way),
    /// It was not found, or went, then and why; it is looked for again.
    Away {
        since: Millis,
        why: SharedString,
    },
    /// It lets this phone in no more.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Pairing {
    #[default]
    None,
    /// A link has this code, and the user did not say yet that they want it: any
    /// page and any app can open one, and who made it could be anybody.
    Asked(Box<Code>),
    Trying,
    Failed(SharedString),
}

/// Much of an entry that was left out.
#[derive(Debug, Clone, Copy)]
struct Left {
    letters: u32,
    /// The user wants it, and it was asked for on this line.
    wanted: bool,
    asked: bool,
}

/// The run that the documents are of, kept with them as one of the phone's own.
const RUN: &str = "run";

fn run_of(of: &Fields) -> Option<u64> {
    of.get(RUN)?.as_u64()
}

/// From how much on two clocks are not the same: less may be how long the line
/// took to tell.
pub(crate) const CLOCKS_DIFFER: Millis = 10_000;

/// What a phone keeps for its next run, beside the documents, with the run they
/// are of, and the drafts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    paired: Option<Computer>,
    acts: List<OnItsWay>,
    /// The files in drafts that are on the computer.
    theirs: Vec<String>,
}

impl Readable for Kept {}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The user scanned a code in the app, or pasted it.
    CodeGiven(String),
    /// The app was opened by a link of its own.
    LinkFollowed(String),
    /// Whether the user wants to pair by the code of a link; or they read why
    /// that came to nothing.
    LinkAnswered(bool),
    /// The phone is to know the computer no more.
    Forgotten,
    /// What the line told since the last frame.
    Heard(Vec<Heard>),
    /// All of this entry is wanted, of which much was left out.
    EntryWanted(ThreadId, EntryId),
    /// More is wanted of what was said in the thread, before what is here.
    EarlierWanted(ThreadId),
    /// The user read why something was not done.
    RefusalRead(ThreadId),
}

/// What the line tells.
#[derive(Debug, Clone)]
pub(crate) enum Heard {
    Paired(Computer),
    NotPaired(String),
    Came,
    Way(Way),
    Found(Place),
    Left(String),
    /// It was let go of, and is looked for as the user is back.
    Rests,
    Refused,
    Told(ToPhone),
    /// What came of [`Order::Put`]: where the file is there.
    IsPut(u64, Result<String, String>),
    /// What came of [`Order::AskEntry`].
    Whole(ThreadId, EntryId, Result<Box<Entry>, String>),
}

/// What the store is to have done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Order {
    Pair(Box<Code>),
    /// Nothing is to be left of the computer here.
    Forget,
    /// Says who this is. It comes before all else on a line.
    Greet,
    Tell(ToComputer),
    /// Puts the file on the computer, under this number.
    Put(u64, String),
    AskEntry(ThreadId, EntryId),
    /// Keeps [`Model::kept_of_computer`] at once: what the user did is not to
    /// be lost.
    Keep,
    /// The documents are others by now.
    KeepCopy,
    /// Tells the user of the thread, or takes back what they were told.
    Notify(ThreadId, Notice),
    TakeBack(ThreadId),
}

impl From<Order> for Effect {
    fn from(order: Order) -> Self {
        Self::Computer(order)
    }
}

impl Effect {
    /// Whether it is done on a phone. All others are of the computer's agents,
    /// folders and programs.
    pub(crate) fn is_a_phones(&self) -> bool {
        matches!(
            self,
            Self::Computer(_)
                | Self::FindNames
                | Self::ListNames(..)
                | Self::CheckPath(..)
                | Self::Write(..)
                | Self::FocusWindow(_)
                | Self::FocusPane(..)
                | Self::HearKeyUp(..)
                | Self::LightPane(..)
                | Self::FocusSearch(_)
                | Self::FocusComposer(_)
                | Self::SendSoon(..)
                | Self::OpenSetup(..)
                | Self::OpenPermissions(_)
                | Self::ChooseFiles(_)
                | Self::SaveSettings
                | Self::SaveWork
                | Self::ApplyTheme(_)
                | Self::Quit
                | Self::FocusFind(_)
                | Self::RestFind(_)
                | Self::Updates(_)
        )
    }
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let Some(of) = &mut model.computer else {
        return Reach::Nothing.into();
    };
    let effects = match message {
        Message::CodeGiven(text) => match text.parse::<Code>() {
            Ok(code) => of.pair(Box::new(code)),
            Err(why) => {
                of.pairing = Pairing::Failed(why.into());
                Vec::new()
            }
        },
        // What is on its way is not given up for a link.
        Message::LinkFollowed(_) if of.pairing == Pairing::Trying => {
            return Reach::Nothing.into();
        }
        Message::LinkFollowed(link) => {
            of.pairing = match link.parse::<Code>() {
                Ok(code) => Pairing::Asked(Box::new(code)),
                Err(why) => Pairing::Failed(why.into()),
            };
            Vec::new()
        }
        Message::LinkAnswered(yes) => match std::mem::take(&mut of.pairing) {
            Pairing::Asked(code) if yes => of.pair(code),
            Pairing::Trying => {
                of.pairing = Pairing::Trying;
                return Reach::Nothing.into();
            }
            _ => Vec::new(),
        },
        Message::Forgotten => model.forget_computer(),
        Message::Heard(heard) => {
            let mut outcome = Outcome::from(Reach::Nothing);
            for heard in heard {
                let of_this = model.line_told(now, heard);
                outcome.reach = outcome.reach.max(of_this.reach);
                outcome.effects.extend(of_this.effects);
            }
            return outcome;
        }
        Message::EntryWanted(thread, entry) => {
            of.wants(thread, entry);
            Vec::new()
        }
        Message::EarlierWanted(id) => {
            let has_more = model.threads.get(&id).is_some_and(has_earlier);
            if of.open != Some(id) || of.earlier.is_some() || !has_more {
                return Reach::Nothing.into();
            }
            of.earlier = Some(id);
            vec![Order::Tell(ToComputer::Earlier { thread: id.0 }).into()]
        }
        Message::RefusalRead(id) => {
            of.does.refused.remove(&id);
            Vec::new()
        }
    };
    effects.into()
}

/// What there is to tell the computer now, and to keep.
pub(super) fn mind(model: &mut Model) -> Vec<Effect> {
    let (front, in_front) = before_user(model);
    let Some(of) = &mut model.computer else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    if matches!(of.line, Line::There(_)) {
        if !of.greeted {
            of.greeted = true;
            effects.push(Order::Greet.into());
        }
        let front = front.filter(|id| of.docs.get(&takes::name_of(*id)).is_some());
        if of.looks != Some((front, in_front)) {
            of.looks = Some((front, in_front));
            let at = front.map(|id| id.0);
            effects.push(Order::Tell(ToComputer::Looks { at, in_front }).into());
        }
        // Told again each time: nothing is told of it while it is not in front.
        let open = front.filter(|_| in_front);
        if of.open != open {
            of.open = open;
            of.earlier = None;
            if let Some((id, thread)) = open.and_then(|id| Some((id, model.threads.get_mut(&id)?)))
            {
                if thread.known == Known::Unread {
                    thread.known = Known::Reading;
                }
                let has = of.said.get(&id).map(|told| Has {
                    run: told.run,
                    from: thread.conversation.first().0,
                    changes: told.changes,
                });
                let thread = id.0;
                effects.push(Order::Tell(ToComputer::Open { thread, has }).into());
                effects.push(Order::TakeBack(id).into());
            }
        }
        effects.extend(of.ask_entries());
        effects.extend(of.does.tell());
    }
    if std::mem::take(&mut of.unkept) {
        effects.push(Order::Keep.into());
    }
    if std::mem::take(&mut of.is_new) {
        effects.push(Order::KeepCopy.into());
    }
    effects
}

/// The thread whose page shows, and whether the user looks at the app at all.
fn before_user(model: &Model) -> (Option<ThreadId>, bool) {
    let front = select::focused(model, WindowId::MAIN).and_then(Kind::thread);
    (front, model.windows.focused().is_some())
}

impl State {
    fn is_there(&self) -> bool {
        matches!(self.line, Line::There(_))
    }

    /// Has the line go to the computer of the code. It leaves the one it is at,
    /// which is looked for again if nothing comes of it.
    fn pair(&mut self, code: Box<Code>) -> Vec<Effect> {
        self.pairing = Pairing::Trying;
        self.line = Line::Looking;
        self.starts_over();
        vec![Order::Pair(code).into()]
    }

    /// The line is gone, or another one is there: what was on its way is lost.
    fn starts_over(&mut self) {
        self.begins = None;
        self.is_told = false;
        self.greeted = false;
        self.looks = None;
        self.open = None;
        self.earlier = None;
        for left in self.left_out.values_mut() {
            left.asked = false;
        }
        self.does.starts_over();
    }

    /// When this app started, as the computer's clock tells. What was told by
    /// another is told anew.
    fn began_at(&mut self, epoch: Millis) {
        let ahead = self.ahead.get_or_insert_default();
        let by = epoch - self.epoch;
        if by.abs() >= CLOCKS_DIFFER {
            self.epoch = epoch;
            *ahead += by;
            self.said.clear();
            self.open = None;
        }
    }

    /// The thread is to be told from nothing: what is here of it is not what
    /// the computer has.
    fn open_anew(&mut self, id: ThreadId) {
        self.said.remove(&id);
        self.open.take_if(|of| *of == id);
    }

    fn wants(&mut self, thread: ThreadId, entry: EntryId) {
        if let Some(left) = self.left_out.get_mut(&(thread, entry)) {
            left.wanted = true;
        }
    }

    fn ask_entries(&mut self) -> Vec<Effect> {
        let wanted = self.left_out.iter_mut();
        let wanted = wanted.filter(|(_, left)| left.wanted && !left.asked);
        wanted
            .map(|(&(thread, entry), left)| {
                left.asked = true;
                Order::AskEntry(thread, entry).into()
            })
            .collect()
    }
}

impl Model {
    /// The app on a phone, with what its last run kept: a copy of the computer's
    /// as that was then. It started at `epoch`.
    pub(crate) fn restore_computer(&mut self, kept: Kept, docs: Docs, epoch: Millis) {
        let mut of = State {
            paired: kept.paired,
            run: docs.get(RUN).and_then(run_of).unwrap_or_default(),
            docs,
            epoch,
            ..State::default()
        };
        of.does.restore(kept.acts.read, kept.theirs);
        self.computer = Some(of);
        self.next_thread = self.next_thread.max(OWN_THREADS);
        // A draft may be of a thread that came since those were kept.
        self.take_docs(0);
        let own = self.threads.keys().copied();
        for id in own.filter(|id| id.0 >= OWN_THREADS).collect::<Vec<_>>() {
            self.make_anew(0, id, true);
        }
        // Nobody looked at any in this run.
        self.recent.clear();
        self.sort_recent();
    }

    pub(crate) fn kept_of_computer(&self) -> Option<Kept> {
        let of = self.computer.as_ref()?;
        let drafts = self.threads.values().flat_map(|of| &of.desk.draft.files);
        let theirs = drafts.filter(|file| of.does.theirs.iter().any(|of| of == file.as_str()));
        Some(Kept {
            paired: of.paired.clone(),
            acts: of.does.acts.clone().into(),
            theirs: theirs.map(ToString::to_string).collect(),
        })
    }

    pub(crate) fn copy_of_computer(&self) -> Option<&Docs> {
        Some(&self.computer.as_ref()?.docs)
    }

    /// The system's clock was set: every time the computer told is anew, as long as
    /// its own clock is taken for the same.
    pub(super) fn computers_clock_set(&mut self, now: Millis, by: Millis) {
        let Some(of) = &mut self.computer else {
            return;
        };
        if let Some(ahead) = &mut of.ahead {
            // That of the computer is what it was.
            *ahead -= by;
            self.take_docs(now);
            return;
        }
        of.epoch += by;
        if let Some(open) = of.open {
            of.open_anew(open);
        }
        self.take_docs(now);
    }

    /// The user unfolded the entry, or folded it.
    pub(super) fn unfolded_by_hand(&mut self, id: ThreadId, entry: EntryId) {
        if chat::unfolded(self, id, entry)
            && let Some(of) = &mut self.computer
        {
            of.wants(id, entry);
        }
    }

    /// Nothing is left of what the computer told, nor of what it was to be.
    fn forget_computer(&mut self) -> Vec<Effect> {
        let ids: Vec<_> = self.threads.keys().copied().collect();
        let mut effects = Vec::new();
        for id in ids {
            effects.extend(self.thread_is_gone(id));
        }
        self.projects.clear();
        self.offers = super::catalog::State::default();
        self.commands = super::commands::State::default();
        let first = settings::Settings::default();
        self.settings.profiles = first.profiles;
        self.settings.default_profile = first.default_profile;
        if let Some(of) = &mut self.computer {
            *of = State {
                epoch: of.epoch,
                ahead: of.ahead,
                ..State::default()
            };
        }
        effects.extend([Order::Forget.into(), Effect::SaveSettings, Effect::SaveWork]);
        effects
    }

    fn line_told(&mut self, now: Millis, heard: Heard) -> Outcome {
        let Some(of) = &mut self.computer else {
            return Reach::Nothing.into();
        };
        let effects = match heard {
            Heard::Paired(computer) => {
                let known = of.paired.as_ref().map(|known| known.key);
                let mut effects = Vec::new();
                if known.is_some_and(|known| known != computer.key) {
                    effects = self.forget_computer();
                }
                if let Some(of) = &mut self.computer {
                    of.paired = Some(computer);
                    of.pairing = Pairing::None;
                    of.line = Line::Looking;
                    of.unkept = true;
                }
                effects
            }
            Heard::NotPaired(why) => {
                of.pairing = Pairing::Failed(why.into());
                Vec::new()
            }
            Heard::Came => {
                of.starts_over();
                of.begins = Some(Begins::default());
                of.line = Line::There(Way::default());
                Vec::new()
            }
            Heard::Way(way) => {
                if of.line == Line::There(way) || !of.is_there() {
                    return Reach::Nothing.into();
                }
                of.line = Line::There(way);
                Vec::new()
            }
            Heard::Found(place) => {
                if let Some(paired) = &mut of.paired {
                    paired.place = place;
                    of.unkept = true;
                }
                return Reach::Nothing.into();
            }
            Heard::Left(why) => {
                let since = match of.line {
                    Line::Away { since, .. } => since,
                    _ => now,
                };
                let why = why.into();
                of.line = Line::Away { since, why };
                of.starts_over();
                Vec::new()
            }
            Heard::Rests => {
                if !of.is_there() {
                    return Reach::Nothing.into();
                }
                of.line = Line::Looking;
                of.starts_over();
                Vec::new()
            }
            Heard::Refused | Heard::Told(ToPhone::Unpaired) => {
                of.starts_over();
                of.line = Line::Refused;
                Vec::new()
            }
            Heard::Told(told) => return self.told_by_computer(now, told),
            Heard::IsPut(number, put) => self.file_is_put(now, number, put),
            Heard::Whole(id, entry, whole) => return self.take_whole(id, entry, whole),
        };
        effects.into()
    }

    fn told_by_computer(&mut self, now: Millis, told: ToPhone) -> Outcome {
        let Some(of) = &mut self.computer else {
            return Reach::Nothing.into();
        };
        match told {
            ToPhone::Hello {
                app,
                name,
                speaks,
                run,
                clock,
            } => {
                of.version = app.into();
                of.speaks = Some(speaks);
                if let Some(begins) = &mut of.begins {
                    begins.run = run;
                }
                if let Some(clock) = clock {
                    of.began_at(clock - now);
                }
                if let Some(paired) = of.paired.as_mut().filter(|of| of.name != name) {
                    paired.name = name;
                    of.unkept = true;
                }
                Reach::Model.into()
            }
            ToPhone::Is(changes) => {
                if let Some(begins) = &mut of.begins {
                    for change in changes {
                        begins.docs.take(change);
                    }
                    return Reach::Nothing.into();
                }
                of.is_new = true;
                let mut effects = Vec::new();
                for change in changes {
                    let name = change.name.clone();
                    if let Some(of) = &mut self.computer {
                        of.docs.take(change);
                    }
                    effects.extend(self.take_doc(now, &name));
                }
                self.sort_recent();
                effects.into()
            }
            ToPhone::Whole => {
                if let Some(Begins { run, mut docs }) = of.begins.take() {
                    docs.is(RUN, [(RUN.to_owned(), run.into())].into_iter().collect());
                    of.docs = docs;
                    // What the user did before saw the one before.
                    of.run = run;
                    of.is_new = true;
                }
                of.is_told = true;
                self.take_all(now).into()
            }
            ToPhone::Said(said) => self.take_said(now, said),
            ToPhone::Done { number, came } => self.is_done(now, number, came).into(),
            ToPhone::News(news) => {
                let id = ThreadId(news.thread);
                let looks = before_user(self) == (Some(id), true);
                let order = match news.notice {
                    None => Order::TakeBack(id),
                    Some(notice) if !looks && self.settings.alerts.notifies(notice.kind) => {
                        Order::Notify(id, notice)
                    }
                    Some(_) => return Reach::Nothing.into(),
                };
                Outcome {
                    reach: Reach::Nothing,
                    effects: vec![order.into()],
                }
            }
            ToPhone::Unpaired => Reach::Nothing.into(),
        }
    }
}

fn has_earlier(thread: &super::Thread) -> bool {
    thread.known == Known::Whole && thread.conversation.first().0 > 0
}

// Selects. On the computer itself there is nothing of all this.

/// Whether the line is at a computer that this phone is being paired with.
pub(crate) fn is_pairing(model: &Model) -> bool {
    let of = model.computer.as_ref();
    of.is_some_and(|of| of.pairing == Pairing::Trying)
}

/// A link that wants the user to pair, and what came of that. A phone that knows no
/// computer tells the rest on the page that it has then.
pub(crate) fn followed(model: &Model) -> Option<&Pairing> {
    let of = model.computer.as_ref()?;
    let shows = match of.pairing {
        Pairing::None => false,
        Pairing::Asked(_) => true,
        Pairing::Trying | Pairing::Failed(_) => of.paired.is_some(),
    };
    shows.then_some(&of.pairing)
}

/// The computer that is to be looked for.
pub(crate) fn reached(model: &Model) -> Option<Key> {
    let of = model.computer.as_ref()?;
    let paired = of.paired.as_ref()?;
    (of.line != Line::Refused).then_some(paired.key)
}

pub(crate) fn is_there(model: &Model) -> bool {
    model.computer.as_ref().is_some_and(State::is_there)
}

/// Which of the two apps is to be updated, where they do not know all that the
/// other says.
pub(crate) fn is_behind(model: &Model) -> Option<&'static str> {
    let there = model.computer.as_ref()?.speaks?;
    match there.cmp(&SPEAKS) {
        Ordering::Equal => None,
        Ordering::Greater => Some(
            "618code on the computer is newer than on this phone. \
            Update it here, or some things are missing.",
        ),
        Ordering::Less => Some(
            "618code on the computer is older than on this phone. \
            Update it there, or some things do not work.",
        ),
    }
}

/// How much was left out of an entry, and whether that is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeftOut {
    pub(crate) letters: u32,
    pub(crate) asked: bool,
}

pub(crate) fn left_out(model: &Model, thread: ThreadId, entry: EntryId) -> Option<LeftOut> {
    let left = model.computer.as_ref()?.left_out.get(&(thread, entry))?;
    Some(LeftOut {
        letters: left.letters,
        asked: left.wanted,
    })
}

/// Whether there is more of what was said in a thread, before what is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Earlier {
    #[default]
    None,
    There,
    /// It is on its way.
    Asked,
}

pub(crate) fn earlier(model: &Model, id: ThreadId) -> Earlier {
    let Some(of) = &model.computer else {
        return Earlier::None;
    };
    match model.threads.get(&id) {
        Some(thread) if has_earlier(thread) => {
            if of.earlier == Some(id) {
                Earlier::Asked
            } else {
                Earlier::There
            }
        }
        _ => Earlier::None,
    }
}

/// The last line the thread's agent said, where what was said in it is not told
/// here.
pub(crate) fn says(model: &Model, id: ThreadId) -> Option<SharedString> {
    let of = model.computer.as_ref()?;
    let says = of.says.get(&id).filter(|_| of.open != Some(id))?;
    Some(says.clone())
}

pub(crate) use does::{adds_folder, is_sending, on_its_way, refused, waiting};

/// Whether the entry is one of what the agent does, of which more may come.
fn still_runs(kind: &EntryKind) -> bool {
    matches!(kind, EntryKind::Tool(call) if call.state == CallState::Running)
}

/// The document of what is kept of an agent, by the rest of its name.
fn agent_called(name: &str) -> Option<crate::agent::Agent> {
    let mut agents = crate::agent::Agent::ALL.into_iter();
    agents.find(|agent| told::agent(*agent) == name)
}
