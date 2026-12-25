//! What of the threads is worth telling a user who looks at something else:
//! that one needs them, failed or finished. This alone decides it, whatever
//! tells it: the system's notifications and the app's sounds.
//!
//! [`mind`] looks at the threads after every change and notices what is new
//! by the entry that says so, so nothing is news twice. It waits a moment
//! before it is told: an agent that asks for three things at once has one
//! thing to tell, and a turn that ended may go on by itself, with a message
//! that waited or with what came of a subagent. What is no longer so by then
//! was no news.
//!
//! Subagents and muted threads are never told of, and what was so as the app
//! began or was read of a past is not new. The thread in front of the user is
//! told of like any other: they may be at a game.
//!
//! What is new in a thread that is out of the way is told as that comes back
//! by itself ([`super::aside`]), which may be because of it.
//!
//! What was told is over once the user looks at the thread or it goes on:
//! its notification goes, and a sound that waited is not made. Sounds wait
//! while Capri has something to do or a microphone is open.

use std::collections::BTreeMap;

use nsh_core::notifications::NotificationPermission;
use nsh_core::prelude::SharedString;

use super::conversation::{Answer, EntryKind};
use super::subagents::{self, Busy};
use super::tabs::Kind as Tab;
use super::thread::{Thread, one_line, wish};
use super::{Effect, EntryId, Millis, Model, Outcome, Reach, Status, ThreadId, WindowId, select};
use crate::agent::Tool;
use crate::plain;

/// How long it waits to be told: for what else is asked for at once, and for
/// whether a turn that ended goes on.
const ASKS_MORE: Millis = 300;
const GOES_ON: Millis = 1_000;
/// What is asked this soon after the user's answer was behind that: a form's
/// next question, or the next of several calls. They look at it.
const BEHIND: Millis = 100;
/// How long one sound does for what comes after it.
const TOGETHER: Millis = 3_000;
/// The longest a sound lasts, with the time it takes to begin.
const SOUNDS: Millis = 1_500;
/// The most letters of a line of a notification.
const MOST: usize = 200;

/// The least urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Finished,
    Failed,
    /// It waits for the user to allow or to answer something.
    NeedsYou,
}

/// What of a thread is new, and the entry that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct News {
    kind: Kind,
    entry: EntryId,
}

/// How far a thread was looked at for news.
#[derive(Debug)]
struct Noticed {
    /// The last entry that was some, told or not.
    entry: EntryId,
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
    /// The system was given a notification of it.
    noted: bool,
    /// Its sound is still to be made.
    to_sound: bool,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    noticed: BTreeMap<ThreadId, Noticed>,
    /// What waits to be told, and until when.
    waits: BTreeMap<ThreadId, (News, Millis)>,
    told: BTreeMap<ThreadId, Told>,
    /// The thread in front of the user, and the last one that was.
    front: Option<ThreadId>,
    last_front: Option<ThreadId>,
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
    effects.extend(model.sound(now));
    effects.extend(model.news.wake(now));
    effects
}

impl State {
    /// Whether something waited until `now`.
    pub(super) fn is_due(&self, now: Millis) -> bool {
        self.wakes.is_some_and(|at| at <= now)
    }

    /// The user brought the thread back: they know how it is.
    pub(super) fn is_known(&mut self, thread: ThreadId) {
        self.waits.remove(&thread);
    }

    /// Asks to be called as the next of what waits is due. What waits for
    /// something else than the time is looked at with every change.
    fn wake(&mut self, now: Millis) -> Option<Effect> {
        self.wakes.take_if(|at| *at <= now);
        let times = self.waits.values().map(|(_, due)| *due);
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
        let mut seen = None;
        if front != self.news.front {
            self.news.front = front;
            if front.is_some() {
                // The one before it was in front as the user went on.
                let last = std::mem::replace(&mut self.news.last_front, front);
                seen = Some([front, last]);
            }
        }
        let threads = &self.threads;
        let is_over = |id: &ThreadId, news: News| {
            let thread = threads.get(id).filter(|thread| can_be_told(thread));
            thread.is_none_or(|thread| !is_so(thread, news))
        };
        let is_aside = |id: &ThreadId| threads.get(id).is_some_and(|of| of.aside.is_some());
        let is_seen = |id: ThreadId| seen.is_some_and(|seen| seen.contains(&Some(id)));
        let waits = &mut self.news.waits;
        waits.retain(|id, (news, _)| !is_over(id, *news) && !(is_aside(id) && is_seen(*id)));
        let told = &mut self.news.told;
        let gone: Vec<_> = told
            .extract_if(.., |id, told| {
                is_seen(*id) || is_aside(id) || is_over(id, told.news)
            })
            .collect();
        let mut effects = Vec::new();
        for (id, told) in gone {
            if is_aside(&id) && !is_seen(id) && !is_over(&id, told.news) {
                // It is told again as the thread is back by itself.
                self.news.waits.insert(id, (told.news, 0));
            }
            effects.extend(told.close(id));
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
            let entry = news.entry;
            let last = state.noticed.get(&id);
            if last.is_some_and(|last| last.entry >= entry) {
                continue;
            }
            let noticed = Noticed {
                entry,
                asks,
                answered,
            };
            state.noticed.insert(id, noticed);
            let settles = match news.kind {
                Kind::NeedsYou if answered.is_some_and(|at| now - at <= BEHIND) => continue,
                // It is the answer to what the user just typed.
                Kind::Finished if thread.only_printed() => continue,
                Kind::NeedsYou => ASKS_MORE,
                Kind::Finished | Kind::Failed => GOES_ON,
            };
            if can_be_told(thread) {
                state.waits.insert(id, (news, now + settles));
            }
        }
    }

    /// Tells what waited for long enough.
    fn tell_due(&mut self, now: Millis) -> Vec<Effect> {
        let due = self.news.waits.iter();
        let due: Vec<_> = due
            .filter(|(_, (_, due))| *due <= now)
            .map(|(&id, &(news, _))| (id, news))
            .collect();
        let mut effects = Vec::new();
        for (id, news) in due {
            let thread = self.threads.get(&id);
            if thread.is_some_and(|thread| thread.aside.is_some()) {
                continue;
            }
            if news.kind == Kind::Finished {
                match self.goes_on_after(id, now) {
                    Busy::No => {}
                    Busy::Working => continue,
                    Busy::Until(then) => {
                        self.news.waits.insert(id, (news, then));
                        continue;
                    }
                }
            }
            self.news.waits.remove(&id);
            let alerts = self.settings.alerts;
            let told = Told {
                news,
                noted: alerts.notifies(news.kind),
                to_sound: alerts.sounds(news.kind),
            };
            if told.noted
                && let Some(notice) = self.write(id, news)
            {
                effects.push(Effect::News(Order::Show(notice)));
            }
            if told.noted || told.to_sound {
                self.news.told.insert(id, told);
            }
        }
        effects
    }

    /// Whether the thread, whose turn finished, begins another by itself.
    fn goes_on_after(&self, id: ThreadId, now: Millis) -> Busy {
        if subagents::waited_for(self, id) {
            return Busy::Working;
        }
        subagents::busy(self, id, now)
    }

    /// Makes one sound for all that was told since the last, once it may.
    fn sound(&mut self, now: Millis) -> Option<Effect> {
        let quiet = self.capri.rests() && !self.voice.hears();
        let alerts = self.settings.alerts;
        let state = &mut self.news;
        if !quiet {
            let goes = state.sounded.take_if(|(_, at)| now - *at < SOUNDS);
            return goes.map(|_| Effect::News(Order::Quiet));
        }
        let wanted = state.told.values_mut().filter_map(|told| {
            // It may be turned off since.
            let wanted = std::mem::take(&mut told.to_sound) && alerts.sounds(told.news.kind);
            wanted.then_some(told.news.kind)
        });
        let kind = wanted.max()?;
        let does = |(last, at): (Kind, Millis)| now - at < TOGETHER && last >= kind;
        if state.sounded.is_some_and(does) {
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
        let entry = thread.conversation.get(news.entry)?;
        let lines = match &entry.kind {
            EntryKind::Approval { asked, .. } => {
                let about = match &asked.tool {
                    Tool::Other { about, .. } => about.as_str(),
                    _ => "",
                };
                [wish(&asked.tool).as_str(), about, asked.reason.as_str()].map(cut)
            }
            EntryKind::Question { asked, .. } => [asked.text.as_str(), "", ""].map(cut),
            _ if news.kind == Kind::Failed => {
                let why = cut(&thread.doing);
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
        let entry = thread.conversation.turns().last()?.end;
        Some(News { kind, entry })
    };
    match thread.status {
        Status::AwaitsApproval | Status::AwaitsAnswer => Some(News {
            kind: Kind::NeedsYou,
            entry: thread.awaited()?,
        }),
        Status::Done => ended(Kind::Finished),
        Status::Failed { seen: false } => ended(Kind::Failed),
        Status::Failed { seen: true } | Status::Idle | Status::Running => None,
    }
}

/// Whether the news are still so, looked at or not.
fn is_so(thread: &Thread, news: News) -> bool {
    match news.kind {
        Kind::NeedsYou => {
            let entry = thread.conversation.get(news.entry);
            entry.is_some_and(|entry| entry.kind.awaits_user())
        }
        Kind::Failed | Kind::Finished => {
            let last = thread.conversation.turns().last();
            !thread.status.in_turn() && last.is_some_and(|turn| turn.end == news.entry)
        }
    }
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

/// `text` in one line of a sensible length, cut at a word.
fn cut(text: &str) -> String {
    let line = one_line(text);
    let Some((end, _)) = line.char_indices().nth(MOST) else {
        return line;
    };
    let line = &line[..end];
    let whole = line.rsplit_once(' ').map_or(line, |(words, _)| words);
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
