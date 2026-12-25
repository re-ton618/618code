//! What of the threads is worth telling a user who looks at something else:
//! that one needs them, failed or finished. This alone decides it, whatever
//! tells it: the system's notifications, the app's sounds, and Capri where the
//! user has her tell of what finished.
//!
//! [`mind`] looks at the threads after every change and notices what is new
//! by the entry that says so, so nothing is news twice. It waits a moment
//! before it is told: an agent that asks for three things at once has one
//! thing to tell, and a turn that ended may go on by itself, with a message
//! that waited or with what came of a subagent. What is no longer so by then
//! was no news.
//!
//! That a thread came to its spending limit has no entry that says so: not
//! every turn that ends for it is kept, a question on the side has none, and the
//! thread may not have been read yet. It goes by how often the thread did, and
//! is so until it may cost more. While a turn runs beside such a question it
//! waits for the end of that.
//!
//! Subagents and muted threads are never told of, and what was so as the app
//! began or was read of a past is not new. The thread in front of the user is
//! told of like any other: they may be at a game.
//!
//! What is new in a thread that is out of the way is told as that comes back
//! by itself ([`super::aside`]), which may be because of it.
//!
//! The user's phones ([`super::phones`]) are told of every kind, whatever is
//! chosen for this computer: each has its own choice. A thread the user has
//! before them on a phone is looked at: that it finished is told nobody.
//!
//! What was told is over once the user looks at the thread or it goes on:
//! its notification goes, and a sound that waited is not made. Sounds wait
//! while Capri has something to do or a microphone is open, and so does what
//! she is to tell, which takes the place of the sound: where she cannot, the
//! sound is made. What finishes at about the same time she tells in one go,
//! and after the sound where a thread needs the user.

use std::collections::BTreeMap;

use nsh_core::notifications::NotificationPermission;
use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::capri::Finish;
use super::conversation::{Answer, EntryKind};
use super::settings::Settings;
use super::spending::REACHED;
use super::subagents::{self, Busy};
use super::tabs::Kind as Tab;
use super::thread::{Thread, one_line, wish};
use super::{
    Effect, EntryId, Millis, Model, Outcome, Reach, Status, ThreadId, WindowId, phones, select,
};
use crate::agent::Tool;
use crate::plain;

/// How long it waits to be told: for what else is asked for at once, and for
/// whether a turn that ended goes on.
const ASKS_MORE: Millis = 300;
const GOES_ON: Millis = 1_000;
/// What is asked this soon after the user's answer was behind that: a form's
/// next question, or the next of several calls. They look at it, but may
/// have left as they answered: it is told once it stays open for this long
/// and they did not come back to it.
const BEHIND: Millis = 100;
const STAYS_OPEN: Millis = 10_000;
/// How long Capri waits for what else finishes, to tell it in one go.
const GATHERS: Millis = 1_500;
/// How long one sound does for what comes after it.
const TOGETHER: Millis = 3_000;
/// The longest a sound lasts, with the time it takes to begin.
const SOUNDS: Millis = 1_500;
/// One that was ended this soon was not heard to its end.
const CUT: Millis = 600;
/// The most letters of a line of a notification.
const MOST: usize = 200;

/// The least urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Finished,
    Failed,
    /// It waits for the user to allow or to answer something.
    NeedsYou,
}

/// What of a thread is new, and the entry that says so; none where that is that
/// it came to its spending limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct News {
    kind: Kind,
    entry: Option<EntryId>,
}

/// How far a thread was looked at for news.
#[derive(Debug)]
struct Noticed {
    /// The last entry that was some, told or not.
    entry: Option<EntryId>,
    /// How often it had come to its limit by then.
    limits: u32,
    /// What it waits for the user to answer.
    asks: Option<EntryId>,
    /// When the user last did.
    answered: Option<Millis>,
}

/// Something that was told, for as long as it is so and the user has not
/// looked.
#[derive(Debug)]
struct Told {
    news: News,
    /// The thread was in front of the user as it was told.
    in_front: bool,
    /// The system was given a notification of it.
    noted: bool,
    /// Its sound is still to be made.
    to_sound: bool,
    /// The last sound was of this too.
    sounded: bool,
    /// Capri is still to tell it, from this time on.
    to_say: Option<Millis>,
}

/// Something that waits to be told.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    news: News,
    /// Until when.
    due: Millis,
    /// It is not told once the user came to the thread.
    if_unseen: bool,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    noticed: BTreeMap<ThreadId, Noticed>,
    waits: BTreeMap<ThreadId, Waiting>,
    told: BTreeMap<ThreadId, Told>,
    /// The thread in front of the user, and the last one that was.
    front: Option<ThreadId>,
    last_front: Option<ThreadId>,
    /// Those the user has before them on their phones.
    on_phones: Vec<ThreadId>,
    /// The last sound, and when.
    sounded: Option<(Kind, Millis)>,
    /// When [`mind`] is called next, at the latest.
    wakes: Option<Millis>,
    /// Whether the system shows notifications; none until it told.
    pub(crate) system: Option<NotificationPermission>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// What waited may be told now.
    Due,
    /// The notification of this thread was pressed.
    Pressed(ThreadId),
    /// Whether the system shows notifications.
    SystemTold(NotificationPermission),
}

/// What the store is to have done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Order {
    /// The system is to show this, in place of the thread's last one.
    Show(Notice),
    /// The one of this thread is to go.
    Close(ThreadId),
    Sound(Kind),
    /// The sound that is made is to end.
    Quiet,
    /// Says [`Message::Due`] after this long.
    LookAfter(Millis),
    /// Asks whether the system shows notifications.
    AskSystem,
}

/// A notification.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Notice {
    pub(crate) thread: ThreadId,
    pub(crate) title: String,
    pub(crate) says: String,
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Due => Reach::Nothing.into(),
        Message::Pressed(id) => {
            let told = model.news.told.remove(&id);
            let mut effects: Vec<_> = told.and_then(|told| told.close(id)).into_iter().collect();
            effects.extend(phones::tell(model, id, None));
            let kind = Tab::Thread(id);
            let home = if model.threads.get(&id).is_some_and(can_be_told) {
                effects.extend(model.show(WindowId::MAIN, kind));
                model.windows.window_of(kind).unwrap_or(WindowId::MAIN)
            } else {
                WindowId::MAIN
            };
            // Where the model has it in front the system may not: a press
            // brings the main one there first.
            let front = Effect::FocusWindow(home);
            if !effects.contains(&front) {
                effects.push(front);
            }
            effects.into()
        }
        Message::SystemTold(shows) if model.news.system == Some(shows) => Reach::Nothing.into(),
        Message::SystemTold(shows) => {
            model.news.system = Some(shows);
            Reach::Model.into()
        }
    }
}

/// Notices what is new in the threads, and has told what is to be told now.
pub(super) fn mind(model: &mut Model, now: Millis) -> Vec<Effect> {
    let mut effects = model.look();
    model.notice(now);
    effects.extend(model.tell_due(now));
    if !she_tells(model) {
        model.news.she_does_not();
    }
    effects.extend(model.sound(now));
    effects.extend(model.have_told(now));
    effects.extend(model.check_untold(now));
    let she_waits = model.capri.waits_to_tell();
    effects.extend(model.news.wake(now, she_waits));
    effects
}

impl State {
    /// Whether something waited until `now`.
    pub(super) fn is_due(&self, now: Millis) -> bool {
        self.wakes.is_some_and(|at| at <= now)
    }

    /// The thread is begun anew: what is known of it by the numbers of its
    /// entries is of others now.
    pub(super) fn forget(&mut self, thread: ThreadId) -> Option<Effect> {
        self.noticed.remove(&thread);
        self.waits.remove(&thread);
        self.told.remove(&thread)?.close(thread)
    }

    /// All there is of the thread. When it is looked again is one for all.
    #[cfg(test)]
    pub(super) fn whole(&self, thread: ThreadId) -> String {
        let Self {
            noticed,
            waits,
            told,
            front,
            last_front,
            on_phones: _,
            sounded: _,
            wakes: _,
            system: _,
        } = self;
        let of = (noticed.get(&thread), waits.get(&thread), told.get(&thread));
        format!("{of:?} {:?}", [front, last_front])
    }

    /// The user brought the thread back: they know how it is.
    pub(super) fn is_known(&mut self, thread: ThreadId) {
        self.waits.remove(&thread);
    }

    /// Capri was to tell of these and did not come to it.
    pub(super) fn tell_again(&mut self, threads: &[Finish]) {
        for told in self.of(threads) {
            told.to_say = Some(0);
        }
    }

    /// She was to tell of these and cannot: the sound is made after all.
    pub(super) fn sounds_instead(&mut self, threads: &[Finish]) {
        for told in self.of(threads) {
            told.to_sound = true;
        }
    }

    fn of(&mut self, threads: &[Finish]) -> impl Iterator<Item = &mut Told> {
        let is = |(id, told): (&ThreadId, &mut Told)| {
            threads
                .iter()
                .any(|(of, entry)| of == id && told.news.entry == Some(*entry))
        };
        let told = self.told.iter_mut();
        told.filter_map(move |(id, told)| is((id, &mut *told)).then_some(told))
    }

    /// The same for all she was to tell, as she does not any more.
    fn she_does_not(&mut self) {
        for told in self.told.values_mut() {
            told.to_sound |= told.to_say.take().is_some();
        }
    }

    /// Whether she is still to tell of this one.
    pub(super) fn is_to_tell(&self, (id, entry): &Finish) -> bool {
        let told = self.told.get(id);
        told.is_some_and(|told| told.to_say.is_some() && told.news.entry == Some(*entry))
    }

    /// The user heard of these.
    pub(super) fn is_told(&mut self, threads: &[Finish]) {
        for told in self.of(threads) {
            told.to_say = None;
        }
    }

    /// Asks to be called as the next of what waits is due. What waits for
    /// something else than the time is looked at with every change.
    /// She may be `she_waits`-ing for the sound to end.
    fn wake(&mut self, now: Millis, she_waits: bool) -> Option<Effect> {
        self.wakes.take_if(|at| *at <= now);
        let to_sound = self.told.values().any(|told| told.to_sound);
        let sound = self.sounded.filter(|_| to_sound);
        let times = self.waits.values().map(|waiting| waiting.due);
        let to_say = self.told.values().filter_map(|told| told.to_say);
        let is_over = self.sounded.map(|(_, at)| at + SOUNDS);
        let she_waits = she_waits || self.told.values().any(|told| told.to_say.is_some());
        let times = times
            .chain(to_say)
            .chain(sound.map(|(_, at)| at + TOGETHER))
            .chain(is_over.filter(|_| she_waits));
        let next = times.filter(|due| *due > now).min()?;
        if self.wakes.is_some_and(|at| at <= next) {
            return None;
        }
        self.wakes = Some(next);
        Some(Effect::News(Order::LookAfter(next - now)))
    }
}

impl Told {
    /// Has its notification go, where there is one.
    fn close(self, thread: ThreadId) -> Option<Effect> {
        self.noted.then_some(Effect::News(Order::Close(thread)))
    }
}

impl Model {
    /// What was told and is over goes.
    fn look(&mut self) -> Vec<Effect> {
        let front = self.windows.focused();
        let front = front.and_then(|window| select::focused(self, window)?.thread());
        // The thread the user came to, and the one they were at before: of
        // that they saw what was told while it was in front.
        let (mut seen, mut left) = (None, None);
        if front != self.news.front {
            self.news.front = front;
            if front.is_some() {
                seen = front;
                left = std::mem::replace(&mut self.news.last_front, front);
            }
        }
        let on_phones = phones::looked_at(self).collect();
        let before = std::mem::replace(&mut self.news.on_phones, on_phones);
        let on_phones = &self.news.on_phones;
        let came_to =
            |id: &ThreadId| seen == Some(*id) || on_phones.contains(id) && !before.contains(id);
        let threads = &self.threads;
        let is_over = |id: &ThreadId, news: News| {
            let thread = threads.get(id).filter(|thread| can_be_told(thread));
            thread.is_none_or(|thread| !is_so(thread, news))
        };
        let is_aside = |id: &ThreadId| threads.get(id).is_some_and(|of| of.aside.is_some());
        let is_seen =
            |id: ThreadId, told: &Told| came_to(&id) || (left == Some(id) && told.in_front);
        self.news.waits.retain(|id, waiting| {
            let is_seen = came_to(id) && (waiting.if_unseen || is_aside(id));
            !is_seen && !is_over(id, waiting.news)
        });
        let told = &mut self.news.told;
        let gone: Vec<_> = told
            .extract_if(.., |id, told| {
                is_seen(*id, told) || is_aside(id) || is_over(id, told.news)
            })
            .collect();
        let mut effects = Vec::new();
        let ids: Vec<_> = gone.iter().map(|(id, _)| *id).collect();
        for (id, told) in gone {
            if is_aside(&id) && !is_seen(id, &told) && !is_over(&id, told.news) {
                // It is told again as the thread is back by itself.
                let waiting = Waiting {
                    news: told.news,
                    due: 0,
                    if_unseen: true,
                };
                self.news.waits.insert(id, waiting);
            }
            effects.extend(told.close(id));
        }
        for id in ids {
            effects.extend(phones::tell(self, id, None));
        }
        effects
    }

    fn notice(&mut self, now: Millis) {
        let state = &mut self.news;
        for (&id, thread) in &self.threads {
            let asks = thread.status.awaits_user().then(|| thread.awaited());
            let asks = asks.flatten();
            let mut answered = None;
            if let Some(last) = state.noticed.get_mut(&id) {
                if last.asks != asks && last.asks.is_some_and(|of| was_answered(thread, of)) {
                    last.answered = Some(now);
                }
                last.asks = asks;
                answered = last.answered;
            }
            let Some(news) = news_of(thread) else {
                continue;
            };
            // A turn that ended at the limit is told as that.
            let entry = news.entry.or_else(|| last_end(thread));
            let last = state.noticed.get(&id);
            let mut limits = last.map_or(0, |last| last.limits);
            // One that was asked before is new as the last is taken back.
            let is_old = |last: &Noticed| {
                let is_withdrawn = |entry| was_withdrawn(thread, entry);
                last.entry >= entry && !(last.entry > entry && last.entry.is_some_and(is_withdrawn))
            };
            let is_old = if news.entry.is_none() {
                std::mem::replace(&mut limits, thread.came_to_limit) == thread.came_to_limit
            } else {
                last.is_some_and(is_old)
            };
            if is_old {
                continue;
            }
            let noticed = Noticed {
                entry,
                limits,
                asks,
                answered,
            };
            state.noticed.insert(id, noticed);
            let is_behind = answered.is_some_and(|at| now - at <= BEHIND);
            let if_unseen = news.kind == Kind::NeedsYou && is_behind;
            let settles = match news.kind {
                Kind::NeedsYou if is_behind => STAYS_OPEN,
                // It is the answer to what the user just typed.
                Kind::Finished if thread.has_no_answer() => continue,
                Kind::NeedsYou => ASKS_MORE,
                Kind::Finished | Kind::Failed => GOES_ON,
            };
            if can_be_told(thread) {
                let waiting = Waiting {
                    news,
                    due: now + settles,
                    if_unseen,
                };
                state.waits.insert(id, waiting);
            }
        }
    }

    /// Tells what waited for long enough.
    fn tell_due(&mut self, now: Millis) -> Vec<Effect> {
        let due = self.news.waits.iter();
        let due: Vec<_> = due
            .filter(|(_, waiting)| waiting.due <= now)
            .map(|(&id, &waiting)| (id, waiting))
            .collect();
        let mut effects = Vec::new();
        for (id, waiting) in due {
            let news = waiting.news;
            let thread = self.threads.get(&id);
            if thread.is_some_and(|thread| thread.aside.is_some()) {
                continue;
            }
            if news.kind == Kind::Finished {
                // They see it there.
                if self.news.on_phones.contains(&id) {
                    self.news.waits.remove(&id);
                    continue;
                }
                match self.goes_on_after(id, now) {
                    Busy::No => {}
                    Busy::Working => continue,
                    Busy::Until(then) => {
                        let waiting = Waiting {
                            due: then,
                            ..waiting
                        };
                        self.news.waits.insert(id, waiting);
                        continue;
                    }
                }
            }
            self.news.waits.remove(&id);
            let alerts = self.settings.alerts;
            let she_says = news.kind == Kind::Finished && she_tells(self);
            let told = Told {
                news,
                in_front: self.news.front == Some(id),
                noted: alerts.notifies(news.kind),
                to_sound: alerts.sounds(news.kind) && !she_says,
                sounded: false,
                to_say: she_says.then_some(now + GATHERS),
            };
            let to_phones = phones::hear_news(self);
            if (told.noted || to_phones)
                && let Some(notice) = self.write(id, news)
            {
                effects.extend(phones::tell(self, id, Some((news.kind, notice.clone()))));
                if told.noted {
                    effects.push(Effect::News(Order::Show(notice)));
                }
            }
            if told.noted || told.to_sound || she_says || to_phones {
                self.news.told.insert(id, told);
            }
        }
        effects
    }

    /// Whether the thread, whose turn finished, begins another by itself.
    pub(super) fn goes_on_after(&self, id: ThreadId, now: Millis) -> Busy {
        if subagents::waited_for(self, id) {
            return Busy::Working;
        }
        subagents::busy(self, id, now)
    }

    /// Has Capri tell of all that finished since the last time, once she may.
    fn have_told(&mut self, now: Millis) -> Vec<Effect> {
        let told = || self.news.told.iter();
        let is_due = told().any(|(_, told)| told.to_say.is_some_and(|at| at <= now));
        let quiet = self.capri.rests() && !self.voice.hears();
        if !is_due || !quiet || is_heard(self, now) {
            return Vec::new();
        }
        let of = told().filter(|(_, told)| told.to_say.is_some());
        let threads = of.filter_map(|(&id, told)| Some((id, told.news.entry?)));
        let threads: Vec<_> = threads.collect();
        for told in self.news.told.values_mut() {
            told.to_say = None;
        }
        self.tell_finished(now, threads)
    }

    /// Whether nobody speaks, neither to the app nor in it. What she is only
    /// about to tell of finished threads can wait.
    fn is_quiet(&self) -> bool {
        self.capri.lets_sound() && !self.voice.hears()
    }

    /// Makes one sound for all that was told since the last, once it may.
    fn sound(&mut self, now: Millis) -> Option<Effect> {
        let quiet = self.is_quiet();
        let alerts = self.settings.alerts;
        let state = &mut self.news;
        if !quiet {
            let (_, at) = state.sounded.take_if(|(_, at)| now - *at < SOUNDS)?;
            if now - at < CUT {
                for told in state.told.values_mut() {
                    told.to_sound |= told.sounded;
                }
            }
            return Some(Effect::News(Order::Quiet));
        }
        for told in state.told.values_mut() {
            // It may be turned off since.
            told.to_sound &= alerts.sounds(told.news.kind);
        }
        let wanted = state.told.values().filter(|told| told.to_sound);
        let kind = wanted.map(|told| told.news.kind).max()?;
        let does = |(last, at): (Kind, Millis)| now - at < TOGETHER && last >= kind;
        let waits = state.sounded.is_some_and(does);
        for told in state.told.values_mut() {
            if waits {
                // That one needs the user is not to be missed: it is heard
                // after the last.
                told.to_sound &= told.news.kind == Kind::NeedsYou;
            } else {
                told.sounded = std::mem::take(&mut told.to_sound);
            }
        }
        if waits {
            return None;
        }
        state.sounded = Some((kind, now));
        Some(Effect::News(Order::Sound(kind)))
    }

    /// The notification of what is new in the thread.
    fn write(&self, id: ThreadId, news: News) -> Option<Notice> {
        let thread = self.threads.get(&id)?;
        let mut title = thread.title.to_string();
        if let Some(project) = self.project(thread.desk.project) {
            title = format!("{title} \u{b7} {}", project.name);
        }
        let entry = news.entry.and_then(|entry| thread.conversation.get(entry));
        let lines = match entry.map(|entry| &entry.kind) {
            Some(EntryKind::Approval { asked, .. }) => {
                let about = match &asked.tool {
                    Tool::Other { about, .. } => about.as_str(),
                    Tool::Brought(brought) => brought.files.as_str(),
                    _ => "",
                };
                [wish(&asked.tool).as_str(), about, asked.reason.as_str()].map(cut)
            }
            Some(EntryKind::Question { asked, .. }) => [asked.text.as_str(), "", ""].map(cut),
            _ if news.kind == Kind::Failed => {
                let is_limit = news.entry.is_none();
                let why = cut(if is_limit { REACHED } else { &thread.doing });
                [format!("Failed: {why}"), String::new(), String::new()]
            }
            _ => ["Finished", answer(thread).as_str(), ""].map(cut),
        };
        let lines: Vec<_> = lines.into_iter().filter(|line| !line.is_empty()).collect();
        Some(Notice {
            thread: id,
            title,
            says: lines.join("\n"),
        })
    }
}

/// Whether the system may still show something.
pub(crate) fn has_shown(model: &Model) -> bool {
    model.news.told.values().any(|told| told.noted)
}

pub(crate) fn is_muted(model: &Model, id: ThreadId) -> bool {
    model.threads.get(&id).is_some_and(|thread| thread.muted)
}

/// Whether Capri tells of what finished, in place of the sound: not where
/// nobody would hear her.
pub(super) fn she_tells(model: &Model) -> bool {
    let Settings { capri, volume, .. } = &model.settings;
    capri.on && capri.tells && *volume > 0
}

/// Whether a sound is made, or is to be as a thread needs the user: what
/// finished is not told over it, nor before it.
pub(super) fn is_heard(model: &Model, now: Millis) -> bool {
    let state = &model.news;
    let is_urgent = |news: News| news.kind > Kind::Finished;
    let is_here = |id: &ThreadId| model.threads.get(id).is_some_and(|of| of.aside.is_none());
    let mut waits = state.waits.iter().filter(|(id, _)| is_here(id));
    let mut told = state.told.values();
    state.sounded.is_some_and(|(_, at)| now - at < SOUNDS)
        || told.any(|told| told.to_sound && is_urgent(told.news))
        || waits.any(|(_, waiting)| is_urgent(waiting.news) && waiting.due - now <= GOES_ON)
}

/// Whether Capri is still to tell that the thread finished with this turn: it
/// did nothing since, and the user has not looked.
pub(super) fn has_finished(model: &Model, (id, entry): Finish) -> bool {
    let news = News {
        kind: Kind::Finished,
        entry: Some(entry),
    };
    let told = model.news.told.get(&id);
    // It may be at its limit by now, which is told of in place of that.
    let thread = model.threads.get(&id).and_then(news_of);
    let is_so = thread.is_none_or(|now| now == news);
    she_tells(model) && is_so && told.is_some_and(|told| told.news == news)
}

/// Whether news of the thread are the user's to hear.
pub(crate) fn can_be_told(thread: &Thread) -> bool {
    thread.parent.is_none() && !thread.archived && !thread.muted
}

/// What the thread is at, where that may be new.
fn news_of(thread: &Thread) -> Option<News> {
    if thread.parent.is_some() {
        return None;
    }
    let ended = |kind| {
        let entry = Some(last_end(thread)?);
        Some(News { kind, entry })
    };
    match thread.status {
        Status::AwaitsApproval | Status::AwaitsAnswer => Some(News {
            kind: Kind::NeedsYou,
            entry: Some(thread.awaited()?),
        }),
        Status::Done | Status::Failed { .. } if thread.is_at_limit() => Some(News {
            kind: Kind::Failed,
            entry: None,
        }),
        Status::Done => ended(Kind::Finished),
        Status::Failed { seen: false } => ended(Kind::Failed),
        Status::Failed { seen: true } | Status::Idle | Status::Running => None,
    }
}

fn last_end(thread: &Thread) -> Option<EntryId> {
    thread.conversation.turns().last().map(|turn| turn.end)
}

/// Whether the news are still so, looked at or not.
fn is_so(thread: &Thread, news: News) -> bool {
    let Some(entry) = news.entry else {
        // Its agent may wake, only to be told so.
        return thread.is_at_limit();
    };
    match news.kind {
        Kind::NeedsYou => {
            let entry = thread.conversation.get(entry);
            entry.is_some_and(|entry| entry.kind.awaits_user())
        }
        Kind::Failed | Kind::Finished => {
            !thread.status.in_turn() && last_end(thread) == Some(entry)
        }
    }
}

/// Whether what was asked is not any more, and nobody answered it.
fn was_withdrawn(thread: &Thread, entry: EntryId) -> bool {
    let entry = thread.conversation.get(entry);
    entry.is_some_and(|entry| {
        matches!(
            entry.kind,
            EntryKind::Approval {
                answer: Answer::Withdrawn,
                ..
            } | EntryKind::Question {
                answer: Answer::Withdrawn,
                ..
            }
        )
    })
}

/// Whether the user gave what was waited for.
fn was_answered(thread: &Thread, entry: EntryId) -> bool {
    let entry = thread.conversation.get(entry);
    entry.is_some_and(|entry| {
        matches!(
            entry.kind,
            EntryKind::Approval {
                answer: Answer::Given(_),
                ..
            } | EntryKind::Question {
                answer: Answer::Given(_),
                ..
            }
        )
    })
}

/// What the last turn came to, in a line.
fn answer(thread: &Thread) -> SharedString {
    let said = thread.conversation.turns().last().and_then(|turn| {
        let entries = thread.conversation.between(turn.answer, turn.end);
        entries.iter().rev().find_map(|entry| match &entry.kind {
            EntryKind::Assistant { text, .. } => plain::last_line(text),
            _ => None,
        })
    });
    said.unwrap_or_default()
}

/// `text` in one line of a sensible length, cut at a word where that keeps
/// most of it.
fn cut(text: &str) -> String {
    let line = one_line(text);
    let Some((end, _)) = line.char_indices().nth(MOST) else {
        return line;
    };
    let line = &line[..end];
    let words = line.rsplit_once(' ').map(|(words, _)| words);
    let whole = words.filter(|words| words.len() * 2 > line.len());
    let whole = whole.unwrap_or(line);
    format!("{whole}\u{2026}")
}

#[cfg(test)]
impl Model {
    /// What the threads are at is not new.
    pub(crate) fn has_no_news(&mut self) {
        self.notice(0);
        self.news.waits.clear();
    }
}
