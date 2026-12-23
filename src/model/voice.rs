//! Speaking a message: from the press of the microphone to the words in the
//! draft. What hears and writes it down is behind the store
//! ([`crate::omp::voice`]), with one of the [`engines`].
//!
//! A capture belongs to a thread, and at most one has the microphone. One
//! begun while another listens ends that one, whose words still go into its
//! own thread's draft. It goes on while other tabs and windows are used, and
//! is dropped with the thread's tab ([`mind`]).
//!
//! The words are put in the draft once, at the end, so that what is typed
//! meanwhile stays; until then they are told over the field. How loud it is
//! and the words so far come many times a second, and reach only that strip
//! ([`crate::store::Store::speech`]).

pub(crate) mod engines;

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;

use self::engines::Ready;
use super::settings::Voice;
use super::tabs::Kind;
use super::threads::{self, Message as ThreadMessage};
use super::{Effect, Millis, Model, Outcome, Reach, ThreadId, WindowId, select};

/// The longest one speaks at once.
pub(crate) const MOST: Millis = 5 * 60_000;
/// A key held for longer than this listens only while it is held.
const HOLD: Millis = 350;
/// How long it is told that nothing was heard.
const BRIEF: Millis = 4_000;
/// How many of the last levels are kept: each is a bar, a tenth of a second.
pub(crate) const LEVELS: usize = 12;

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) engines: engines::State,
    /// One a thread at most. All but the last are being written down.
    captures: Vec<Capture>,
    /// What is told of the last one of a thread, or keeps one from it.
    notices: BTreeMap<ThreadId, Notice>,
    /// Where the caret is in the drafts, in UTF-16 units. It may be past the
    /// end of one that was changed since by the app.
    carets: BTreeMap<ThreadId, u32>,
    /// The key that began to listen, until it is let go.
    key: Option<Key>,
    /// The number of the last capture. What is still told of one that is
    /// gone is not of the next.
    last: u32,
}

/// Something that is spoken.
#[derive(Debug)]
pub(crate) struct Capture {
    number: u32,
    thread: ThreadId,
    stage: Stage,
    /// When it began to listen.
    since: Millis,
    /// How loud it was lately, from 0 to 1, the last one last.
    pub(crate) levels: [f32; LEVELS],
    /// What was made out so far.
    pub(crate) words: SharedString,
    /// The message goes out once the words are in.
    sends: bool,
    /// It was ended as it took too long.
    long: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The microphone is about to open.
    Starting,
    Recording,
    /// The microphone is closed, and the last words are on their way.
    Finishing,
}

#[derive(Debug, Clone, PartialEq)]
enum Notice {
    /// There is no engine that is ready: the user is to have one.
    Setup,
    Failed(SharedString),
    /// It ended after [`MOST`].
    Long,
    /// Nothing was heard, at this time.
    Silence(Millis),
}

/// A key held down in a window.
#[derive(Debug, Clone, Copy)]
struct Key {
    at: Millis,
    window: WindowId,
    thread: ThreadId,
}

/// What the strip over the field tells.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Strip {
    Starting,
    Recording { since: Millis },
    Finishing,
    Setup,
    Failed(SharedString),
    Long,
    Silence,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Engines(engines::Message),
    /// The thread's microphone was pressed: it listens, or no longer does.
    Pressed(ThreadId),
    /// The key that began to listen was let go.
    Released,
    /// Another key was pressed while that was down: it was let go too soon
    /// to be heard, so it was a tap.
    Tapped,
    /// What is spoken for the thread is not wanted, nor what is told of it.
    Discarded(ThreadId),
    CaretMoved(ThreadId, u32),
    /// Everything that was heard since the last frame, by the numbers of the
    /// captures.
    Heard(Vec<(u32, News)>),
    /// Time went on ([`mind`]).
    Ticked,
}

/// What is told of a capture.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum News {
    /// The microphone is open.
    Recording,
    Level(f32),
    /// All that was made out so far.
    Words(String),
    /// It is over, with all of its words. After an error there may be some.
    Ended {
        words: String,
        error: Option<String>,
    },
}

/// What the store is to have done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Order {
    /// The capture of this number is to begin, once none is under way.
    Start(u32, Voice),
    /// The microphone is to be closed.
    Stop(u32),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Engines(message) => engines::update(model, message),
        Message::Pressed(thread) => {
            let mut effects = model.speak(thread);
            // To type on, send it or give it up from the keyboard.
            effects.push(Effect::FocusComposer(thread));
            effects.into()
        }
        Message::Released => model.let_go(now).into(),
        Message::Tapped => {
            let key = model.voice.key.take();
            let typed = key.map(|key| Effect::FocusComposer(key.thread));
            typed.into_iter().collect::<Vec<_>>().into()
        }
        Message::Discarded(thread) => {
            model.voice.notices.remove(&thread);
            let mut effects = model.hush(thread);
            effects.push(Effect::FocusComposer(thread));
            effects.into()
        }
        Message::CaretMoved(thread, at) => {
            model.voice.carets.insert(thread, at);
            Reach::Nothing.into()
        }
        Message::Heard(news) => {
            let mut outcome = Outcome::from(Reach::Nothing);
            for (number, news) in news {
                let Outcome { reach, effects } = model.heard(now, number, news);
                outcome.reach = outcome.reach.max(reach);
                outcome.effects.extend(effects);
            }
            outcome
        }
        Message::Ticked => Reach::Nothing.into(),
    }
}

/// What holds whatever was done: a microphone listens only for a thread
/// that has a tab, not without end, and not once it was turned off. None
/// where nothing had to change.
pub(super) fn mind(model: &mut Model, now: Millis) -> Option<Vec<Effect>> {
    if model.voice.rests() {
        return None;
    }
    let mut effects = Vec::new();
    let on = model.settings.voice.on;
    let left: Vec<_> = model
        .voice
        .captures
        .iter()
        .filter(|of| match of.stage {
            Stage::Starting | Stage::Recording => !(on && has_tab(model, of.thread)),
            // The words are still the thread's, if that is there.
            Stage::Finishing => model.threads.get(&of.thread).is_none_or(|of| of.archived),
        })
        .map(|of| of.thread)
        .collect();
    let mut changed = !left.is_empty();
    for thread in left {
        effects.extend(model.hush(thread));
    }

    let long = |of: &&mut Capture| of.stage == Stage::Recording && now - of.since >= MOST;
    if let Some(capture) = model.voice.captures.iter_mut().find(long) {
        capture.long = true;
        let thread = capture.thread;
        effects.extend(model.finish(thread));
        changed = true;
    }

    let mut notices = std::mem::take(&mut model.voice.notices);
    let told = notices.len();
    notices.retain(|&thread, notice| {
        let past = matches!(notice, Notice::Silence(at) if now - *at >= BRIEF);
        on && has_tab(model, thread) && !past
    });
    changed |= notices.len() != told;
    model.voice.notices = notices;

    // A window that is left never tells that the key came up.
    let window = model.voice.key.map(|key| key.window);
    if window.is_some() && window != model.windows.focused() {
        effects.extend(model.let_go(now));
        changed = true;
    }
    changed.then_some(effects)
}

fn has_tab(model: &Model, thread: ThreadId) -> bool {
    model.windows.window_of(Kind::Thread(thread)).is_some()
}

impl State {
    /// Nothing is spoken nor told of it.
    pub(crate) fn rests(&self) -> bool {
        self.captures.is_empty() && self.notices.is_empty() && self.key.is_none()
    }

    /// Whether the key that began to listen is still down.
    pub(crate) fn key_is_down(&self) -> bool {
        self.key.is_some()
    }

    pub(crate) fn capture(&self, thread: ThreadId) -> Option<&Capture> {
        self.captures.iter().find(|of| of.thread == thread)
    }

    /// The thread the microphone is open for, or about to be.
    fn listens(&self) -> Option<ThreadId> {
        let open = self.captures.iter().find(|of| of.stage != Stage::Finishing);
        open.map(|of| of.thread)
    }
}

impl Model {
    /// The key was pressed in `window`, with this tab in front.
    pub(super) fn speak_by_key(
        &mut self,
        now: Millis,
        window: WindowId,
        focus: Option<Kind>,
    ) -> Vec<Effect> {
        let Some(thread) = focus.and_then(Kind::thread) else {
            return Vec::new();
        };
        self.voice.key = None;
        let mut effects = self.speak(thread);
        if self.voice.listens() == Some(thread) {
            self.voice.key = Some(Key {
                at: now,
                window,
                thread,
            });
            // The composer's field does not tell that a key comes up; its
            // pane does, and the field has the keyboard back after.
            effects.push(Effect::HearKeyUp(window, Kind::Thread(thread)));
        } else {
            effects.push(Effect::FocusComposer(thread));
        }
        effects
    }

    /// The key came up: a tap goes on listening, a hold does not.
    fn let_go(&mut self, now: Millis) -> Vec<Effect> {
        let Some(Key { at, thread, .. }) = self.voice.key.take() else {
            return Vec::new();
        };
        let mut effects = vec![Effect::FocusComposer(thread)];
        if now - at >= HOLD {
            effects.extend(self.finish(thread));
        }
        effects
    }

    /// Listens for the thread or, if it does, no longer.
    fn speak(&mut self, thread: ThreadId) -> Vec<Effect> {
        let own = |of: &super::Thread| of.parent.is_none();
        if !self.settings.voice.on || !self.threads.get(&thread).is_some_and(own) {
            return Vec::new();
        }
        if self.voice.capture(thread).is_some() {
            return self.finish(thread);
        }
        if engines::in_use(self).is_none_or(|engine| engine.ready != Ready::Yes) {
            self.voice.notices.insert(thread, Notice::Setup);
            return Vec::new();
        }
        self.voice.notices.remove(&thread);
        let mut effects = match self.voice.listens() {
            Some(other) => self.finish(other),
            None => Vec::new(),
        };
        self.voice.last += 1;
        let number = self.voice.last;
        self.voice.captures.push(Capture {
            number,
            thread,
            stage: Stage::Starting,
            since: 0,
            levels: [0.0; LEVELS],
            words: SharedString::default(),
            sends: false,
            long: false,
        });
        let start = Order::Start(number, self.settings.voice.clone());
        effects.push(Effect::Voice(start));
        effects
    }

    /// Closes the thread's microphone and has what was said written down.
    /// Nothing was where it had not opened yet.
    fn finish(&mut self, thread: ThreadId) -> Vec<Effect> {
        let mut captures = self.voice.captures.iter_mut();
        match captures.find(|of| of.thread == thread) {
            Some(capture) if capture.stage == Stage::Recording => {
                capture.stage = Stage::Finishing;
                vec![Effect::Voice(Order::Stop(capture.number))]
            }
            Some(capture) if capture.stage == Stage::Starting => self.hush(thread),
            _ => Vec::new(),
        }
    }

    /// Closes the thread's microphone; what was said is lost.
    fn hush(&mut self, thread: ThreadId) -> Vec<Effect> {
        if self.voice.key.is_some_and(|key| key.thread == thread) {
            self.voice.key = None;
        }
        let of_thread = |of: &mut Capture| of.thread == thread;
        let mut gone = self.voice.captures.extract_if(.., of_thread);
        match gone.next() {
            Some(of) if of.stage != Stage::Finishing => {
                vec![Effect::Voice(Order::Stop(of.number))]
            }
            _ => Vec::new(),
        }
    }

    fn heard(&mut self, now: Millis, number: u32, news: News) -> Outcome {
        let mut captures = self.voice.captures.iter_mut();
        // Late: it was given up.
        let Some(capture) = captures.find(|of| of.number == number) else {
            return Reach::Nothing.into();
        };
        match news {
            News::Recording => {
                // It may have been ended at the same moment.
                if capture.stage != Stage::Starting {
                    return Reach::Nothing.into();
                }
                capture.stage = Stage::Recording;
                capture.since = now;
                Reach::Model.into()
            }
            News::Level(level) => {
                capture.levels.rotate_left(1);
                capture.levels[LEVELS - 1] = level;
                Reach::Nothing.into()
            }
            News::Words(words) => {
                capture.words = words.into();
                Reach::Nothing.into()
            }
            News::Ended { words, error } => {
                let at = self
                    .voice
                    .captures
                    .iter()
                    .position(|of| of.number == number);
                let capture = self.voice.captures.remove(at.expect("it was just found"));
                self.written_down(now, capture, words, error).into()
            }
        }
    }

    /// Puts the words in the draft, and sends that if it was to be sent.
    fn written_down(
        &mut self,
        now: Millis,
        capture: Capture,
        words: String,
        error: Option<String>,
    ) -> Vec<Effect> {
        let thread = capture.thread;
        if self.voice.key.is_some_and(|key| key.thread == thread) {
            self.voice.key = None;
        }
        // What was made out before it broke down is better than nothing.
        let words = match &error {
            Some(_) if words.trim().is_empty() => capture.words.as_str(),
            _ => &words,
        }
        .trim();
        let mut effects = Vec::new();
        if !words.is_empty()
            && let Some(of) = self.threads.get_mut(&thread)
        {
            let caret = self.voice.carets.get(&thread).copied();
            let (text, caret) = put(&of.desk.draft.text, caret, words);
            of.desk.draft.text = text;
            self.voice.carets.insert(thread, caret);
            effects.extend([Effect::SaveWork, Effect::PlaceCaret(thread, caret)]);
        }
        let notice = match error {
            Some(why) => Some(Notice::Failed(why.into())),
            None if capture.long => Some(Notice::Long),
            None if capture.sends && self.can_send(thread) => {
                let sent = threads::update(self, now, ThreadMessage::Sent(thread));
                effects.extend(sent.effects);
                None
            }
            None if words.is_empty() => Some(Notice::Silence(now)),
            None => None,
        };
        if let Some(notice) = notice {
            self.voice.notices.insert(thread, notice);
        }
        effects
    }

    /// The thread's message is to be sent: whether it waits for words that
    /// are still to come, and what is to be done for them. One that does not
    /// listen yet is given up.
    pub(super) fn send_waits(&mut self, thread: ThreadId) -> (bool, Vec<Effect>) {
        let mut captures = self.voice.captures.iter_mut();
        match captures.find(|of| of.thread == thread) {
            Some(capture) if capture.stage != Stage::Starting => {
                capture.sends = true;
                (true, self.finish(thread))
            }
            Some(_) => (false, self.hush(thread)),
            None => (false, Vec::new()),
        }
    }
}

/// `draft` with `words` at the caret, or at its end where that is not known,
/// a space around them where one fits, and the caret after them.
fn put(draft: &str, caret: Option<u32>, words: &str) -> (String, u32) {
    let mut units = 0;
    let at = draft.char_indices().find_map(|(at, letter)| {
        if Some(units) == caret {
            return Some(at);
        }
        units += letter.len_utf16() as u32;
        None
    });
    let (before, after) = draft.split_at(at.unwrap_or(draft.len()));
    let opens = |last: char| last.is_whitespace() || "([{\"'\u{201c}\u{2018}".contains(last);
    let closes = |next: char| next.is_whitespace() || ".,;:!?)]}\"'\u{201d}\u{2019}".contains(next);
    let gap = |none: bool| if none { "" } else { " " };
    let left = gap(before.chars().next_back().is_none_or(opens));
    let right = gap(after.chars().next().is_none_or(closes));
    let spoken = format!("{before}{left}{words}");
    let caret = spoken.encode_utf16().count() as u32;
    (format!("{spoken}{right}{after}"), caret)
}

// Selects.

pub(crate) fn stage(model: &Model, thread: ThreadId) -> Option<Stage> {
    model.voice.capture(thread).map(|of| of.stage)
}

/// Whether sending the thread's message has it wait for what is spoken.
pub(crate) fn can_send(model: &Model, thread: ThreadId) -> bool {
    let capture = model.voice.capture(thread);
    capture.is_some_and(|of| of.stage != Stage::Starting && !of.sends)
}

/// What is told over the thread's field, if anything.
pub(crate) fn strip(model: &Model, thread: ThreadId) -> Option<Strip> {
    if let Some(capture) = model.voice.capture(thread) {
        return Some(match capture.stage {
            Stage::Starting => Strip::Starting,
            Stage::Recording => Strip::Recording {
                since: capture.since,
            },
            Stage::Finishing => Strip::Finishing,
        });
    }
    Some(match model.voice.notices.get(&thread)? {
        Notice::Setup => Strip::Setup,
        Notice::Failed(why) => Strip::Failed(why.clone()),
        Notice::Long => Strip::Long,
        Notice::Silence(_) => Strip::Silence,
    })
}

/// The thread the microphone is open for, unless its composer is in sight in
/// `window`, whose workspace shows one pane at a time if it is `narrow`.
pub(crate) fn listens_unseen(model: &Model, window: WindowId, narrow: bool) -> Option<ThreadId> {
    let thread = model.voice.listens()?;
    let kind = Kind::Thread(thread);
    let in_sight = model.windows.get(window).is_some_and(|of| {
        let alone = narrow || of.tabs.zoomed().is_some();
        select::focused(model, window) == Some(kind) || (!alone && of.tabs.shows(kind))
    });
    (!in_sight).then_some(thread)
}
