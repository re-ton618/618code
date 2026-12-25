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
use super::aim::Aimed;
use super::field::{Field, Written, byte_at, units};
use super::settings::Voice;
use super::steering::Way;
use super::tabs::Kind;
use super::terminals;
use super::{Effect, Millis, Model, Outcome, Reach, ThreadId, WindowId, select};

/// The longest one speaks at once.
pub(crate) const MOST: Millis = 5 * 60_000;
/// A key held for longer than this listens only while it is held.
const HOLD: Millis = 350;
/// How long it is told that nothing was heard.
const BRIEF: Millis = 4_000;
/// How long a field has to take the words, which it does at once: past that
/// it went from the screen before it could.
const TAKES: Millis = 1_000;
/// How many of the last levels are kept: each is a bar, a tenth of a second.
pub(crate) const LEVELS: usize = 12;

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) engines: engines::State,
    /// One a thread at most. All but the last are being written down.
    captures: Vec<Capture>,
    /// What is told of the last one of a thread, or keeps one from it.
    notices: BTreeMap<ThreadId, Notice>,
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
    sends: Option<Way>,
    /// What the words are meant for, from when it began.
    pub(super) aim: Aimed,
    /// It was ended as it took too long.
    long: bool,
    /// What came of it, until that is in the draft.
    came: Option<Came>,
}

#[derive(Debug)]
struct Came {
    words: String,
    error: Option<String>,
    /// What is on its way to the field: since when, and how often the draft
    /// had that text before.
    written: Option<(Written, Millis, usize)>,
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
    /// The key was let go before the microphone was open, at this time.
    Early(Millis),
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
    Early,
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
    /// The microphone is to be closed, and what was said written down.
    Stop(u32),
    /// Nobody waits for what was said any more.
    Drop(u32),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Engines(message) => engines::update(model, message),
        Message::Pressed(thread) => {
            let mut effects = model.speak(now, thread);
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

    // The field went from the screen before it had the words.
    let late = model.voice.captures.iter_mut().find_map(|of| {
        let since = |(_, since, _): &mut (Written, Millis, usize)| now - *since >= TAKES;
        let (written, ..) = of.came.as_mut()?.written.take_if(since)?;
        Some((of.thread, written))
    });
    if let Some((thread, written)) = late {
        model.write_unseen(now, thread, written);
        effects.push(Effect::SaveWork);
        effects.extend(model.settle(now, thread));
        changed = true;
    }

    let mut notices = std::mem::take(&mut model.voice.notices);
    let told = notices.len();
    notices.retain(|&thread, notice| {
        let past = matches!(notice, Notice::Silence(at) | Notice::Early(at) if now - *at >= BRIEF);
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

    /// Whether a microphone is open or about to be, or what it heard is
    /// still on its way.
    pub(super) fn hears(&self) -> bool {
        self.captures.iter().any(|of| of.came.is_none())
    }

    /// The number of the next capture.
    pub(super) fn number(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    /// Whether the key that began to listen is still down.
    pub(crate) fn key_is_down(&self) -> bool {
        self.key.is_some()
    }

    pub(crate) fn capture(&self, thread: ThreadId) -> Option<&Capture> {
        self.captures.iter().find(|of| of.thread == thread)
    }

    /// Whether there is something spoken for the thread that is yet to be
    /// written in its draft.
    pub(super) fn spells(&self, thread: ThreadId) -> bool {
        let capture = self.capture(thread);
        capture.is_some_and(|of| of.stage != Stage::Starting)
    }

    /// What is spoken for the thread is meant for something else now.
    pub(super) fn aim(&mut self, thread: ThreadId, aim: Aimed) {
        let mut captures = self.captures.iter_mut();
        if let Some(capture) = captures.find(|of| of.thread == thread) {
            capture.aim = aim;
        }
    }

    /// The thread the microphone is open for, or about to be.
    pub(super) fn listens(&self) -> Option<ThreadId> {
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
        let mut effects = self.speak(now, thread);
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
            if stage(self, thread) == Some(Stage::Starting) {
                self.voice.notices.insert(thread, Notice::Early(now));
            }
            effects.extend(self.finish(thread));
        }
        effects
    }

    /// Listens for the thread or, if it does, no longer.
    fn speak(&mut self, now: Millis, thread: ThreadId) -> Vec<Effect> {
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
        let mut effects = self.end_dictation();
        effects.extend(self.capri.give_way());
        let number = self.voice.number();
        let aim = self.aim_of_words(now, thread);
        self.voice.captures.push(Capture {
            number,
            thread,
            stage: Stage::Starting,
            since: 0,
            levels: [0.0; LEVELS],
            words: SharedString::default(),
            sends: None,
            aim,
            long: false,
            came: None,
        });
        let start = Order::Start(number, self.settings.voice.clone());
        effects.push(Effect::Voice(start));
        effects.extend(self.make_ready(now, thread));
        effects
    }

    /// Closes the microphone of the thread that has it, if one does.
    pub(super) fn end_dictation(&mut self) -> Vec<Effect> {
        match self.voice.listens() {
            Some(thread) => self.finish(thread),
            None => Vec::new(),
        }
    }

    /// Closes the thread's microphone and has what was said written down.
    /// Nothing was where it had not opened yet.
    pub(super) fn finish(&mut self, thread: ThreadId) -> Vec<Effect> {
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
        let dropped = gone.next().map(|of| Order::Drop(of.number));
        dropped.map(Effect::Voice).into_iter().collect()
    }

    fn heard(&mut self, now: Millis, number: u32, news: News) -> Outcome {
        if self.capri.hears(number) {
            return self.capri_heard(now, news);
        }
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
                // What was made out before it broke down is better than
                // nothing.
                let words = if error.is_some() && words.trim().is_empty() {
                    capture.words.as_str()
                } else {
                    &words
                };
                let words = words.trim().to_owned();
                capture.stage = Stage::Finishing;
                capture.came = Some(Came {
                    words,
                    error,
                    written: None,
                });
                let thread = capture.thread;
                self.voice.key.take_if(|key| key.thread == thread);
                self.write_down(now, thread).into()
            }
        }
    }

    /// Has the words written in the draft, unless an input method is at work
    /// there: they wait for it.
    fn write_down(&mut self, now: Millis, thread: ThreadId) -> Vec<Effect> {
        let field = self.field.of(thread);
        let Some(of) = self.threads.get(&thread) else {
            return Vec::new();
        };
        let mut captures = self.voice.captures.iter_mut();
        let capture = captures.find(|of| of.thread == thread);
        let Some(came) = capture.and_then(|of| of.came.as_mut()) else {
            return Vec::new();
        };
        if came.words.is_empty() {
            return self.settle(now, thread);
        }
        if field.composing || came.written.is_some() {
            return Vec::new();
        }
        let draft = &of.desk.draft.text;
        let written = put(draft, field, &came.words);
        let had = draft.matches(&written.text).count();
        came.written = Some((written.clone(), now, had));
        vec![Effect::Write(thread, written)]
    }

    /// An input method is done in the thread's field; none if nothing
    /// waited for that.
    pub(super) fn composed(&mut self, now: Millis, thread: ThreadId) -> Option<Vec<Effect>> {
        let came = self.voice.capture(thread)?.came.as_ref()?;
        came.written.is_none().then(|| self.write_down(now, thread))
    }

    /// The thread's draft is another: the words may be in it.
    pub(super) fn draft_changed(&mut self, now: Millis, thread: ThreadId) -> Vec<Effect> {
        let written = |capture: &Capture| {
            let (written, _, had) = capture.came.as_ref()?.written.as_ref()?;
            let draft = &self.desk(thread)?.draft.text;
            Some(draft.matches(&written.text).count() > *had)
        };
        if self.voice.capture(thread).and_then(written) == Some(true) {
            self.settle(now, thread)
        } else {
            Vec::new()
        }
    }

    /// The capture is over and its words are in the draft: that is sent if
    /// it was to be, and else it is told what there is to tell.
    fn settle(&mut self, now: Millis, thread: ThreadId) -> Vec<Effect> {
        let done = |of: &mut Capture| of.thread == thread && of.came.is_some();
        let Some(capture) = self.voice.captures.extract_if(.., done).next() else {
            return Vec::new();
        };
        let Some(Came { words, error, .. }) = capture.came else {
            return Vec::new();
        };
        let writes = error.is_none() && !words.is_empty();
        let sends = capture.sends.filter(|_| writes);
        let sends = sends.filter(|_| self.keeps_aim(now, thread));
        let notice = match error {
            Some(why) => Notice::Failed(why.into()),
            None if words.is_empty() => Notice::Silence(now),
            None if let Some(way) = sends => {
                return vec![Effect::SendSoon(thread, way)];
            }
            None if capture.long => Notice::Long,
            None => return Vec::new(),
        };
        self.voice.notices.insert(thread, notice);
        Vec::new()
    }

    /// The thread's message is to be sent: whether it waits for words that
    /// are still to come, and what is to be done for them. One that does not
    /// listen yet is given up.
    pub(super) fn send_waits(&mut self, thread: ThreadId, way: Way) -> (bool, Vec<Effect>) {
        let mut captures = self.voice.captures.iter_mut();
        match captures.find(|of| of.thread == thread) {
            Some(capture) if capture.stage != Stage::Starting => {
                capture.sends = Some(way);
                (true, self.finish(thread))
            }
            Some(_) => (false, self.hush(thread)),
            None => (false, Vec::new()),
        }
    }

    /// What is spoken in a thread goes on in the one that takes its place,
    /// but for a message that is sent already.
    pub(super) fn speak_on(&mut self, from: ThreadId, to: ThreadId) {
        let voice = &mut self.voice;
        let mut captures = voice.captures.iter_mut();
        let moves = |of: &&mut Capture| of.thread == from && of.sends.is_none();
        if let Some(capture) = captures.find(moves) {
            capture.thread = to;
            // Nothing is asked there.
            capture.aim = Aimed::default();
            if let Some(key) = voice.key.as_mut().filter(|key| key.thread == from) {
                key.thread = to;
            }
        }
    }

    /// The turn was stopped: a message that waits for its words stays in the
    /// draft with them.
    pub(super) fn keep_words(&mut self, thread: ThreadId) {
        let mut captures = self.voice.captures.iter_mut();
        if let Some(capture) = captures.find(|of| of.thread == thread) {
            capture.sends = None;
        }
    }
}

/// How `words` go in the draft: at the caret, or at its end where the field
/// was never used, with a space around them where one fits. What is selected
/// stays: they go after it.
fn put(draft: &str, field: Field, words: &str) -> Written {
    let at = field.selected.map_or(u32::MAX, |(_, end)| end);
    let byte = byte_at(draft, at);
    let (before, after) = draft.split_at(byte);
    let opens = |last: char| last.is_whitespace() || "([{\"'\u{201c}\u{2018}".contains(last);
    let closes = |next: char| next.is_whitespace() || ".,;:!?)]}\"'\u{201d}\u{2019}".contains(next);
    let gap = |none: bool| if none { "" } else { " " };
    let left = gap(before.chars().next_back().is_none_or(opens));
    let right = gap(after.chars().next().is_none_or(closes));
    // Where one types the caret may be a key further by now.
    let at = field.caret().is_none().then(|| units(before));
    Written {
        over: at.map(|at| at..at),
        text: format!("{left}{words}{right}"),
        caret: None,
        takes_keyboard: false,
    }
}

// Selects.

pub(crate) fn stage(model: &Model, thread: ThreadId) -> Option<Stage> {
    model.voice.capture(thread).map(|of| of.stage)
}

/// Whether sending the thread's message has it wait for what is spoken.
pub(crate) fn can_send(model: &Model, thread: ThreadId) -> bool {
    let capture = model.voice.capture(thread);
    capture.is_some_and(|of| of.stage != Stage::Starting && of.sends.is_none())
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
        Notice::Early(_) => Strip::Early,
    })
}

/// The thread the microphone is open for, unless its composer is in sight in
/// `window`, whose workspace shows one pane at a time if it is `narrow`. Under
/// a terminal nothing of the workspace is: that lies over it.
pub(crate) fn listens_unseen(model: &Model, window: WindowId, narrow: bool) -> Option<ThreadId> {
    let thread = model.voice.listens()?;
    let kind = Kind::Thread(thread);
    let covered = terminals::shown(model, window).is_some();
    let in_sight = !covered
        && model.windows.get(window).is_some_and(|of| {
            let alone = narrow || of.tabs.zoomed().is_some();
            select::focused(model, window) == Some(kind) || (!alone && of.tabs.shows(kind))
        });
    (!in_sight).then_some(thread)
}
