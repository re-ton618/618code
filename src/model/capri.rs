//! Capri: whom the user asks, by voice and from anywhere, what the threads
//! are up to, and who tells it in a few spoken words. She only reads and
//! talks: nothing she does reaches a thread.
//!
//! A press of her key begins to listen, the next one ends that, and what
//! was said goes to a model of its own with what the threads did lately
//! ([`brief`]). Her answer is spoken. A press while she thinks or talks cuts
//! her off and listens again. The user is likely to look at something else,
//! so what goes wrong is spoken too. While a thread's microphone is open she
//! waits with what she has to say, or it would be in what is written down.
//!
//! She is one conversation that goes on. Each question has the threads as
//! they are then, and of the talk the last few exchanges in words, so it
//! never grows too long. After [`GOES_ON`] without a word the next one
//! begins anew, and has the end of the last one to go back to.
//!
//! What hears, thinks and speaks is behind the store ([`crate::omp::capri`]).

pub(crate) mod brief;

use nsh_core::prelude::SharedString;

use super::catalog::{self, Asked};
use super::settings::Settings;
use super::voice::engines::{self, Ready};
use super::voice::{self, News, Stage};
use super::{Effect, Millis, Model, Outcome, Reach};
use crate::agent::Effort;

/// Her key, the system's: it is heard whichever app has the keyboard.
pub(crate) const KEY: &str = "alt+`";
/// The longest one question is listened to: a key that was forgotten is not
/// to have a whole evening written down.
pub(crate) const MOST: Millis = 60_000;
/// How long she thinks before she says that she does.
pub(crate) const PATIENCE: Millis = 4_000;
/// How long until she gives up on her model.
pub(crate) const GIVES_UP: Millis = 45_000;
/// How long a talk goes on without a word.
pub(crate) const GOES_ON: Millis = 3 * 60 * 60_000;
/// How many exchanges of a talk she has in mind, and of the one before.
const IN_MIND: usize = 10;
const OF_EARLIER: usize = 3;

const TOO_SOON: &str = "Hang on, I wasn't listening yet. Go again.";
const NO_EARS: &str =
    "I can't hear you yet. Pick what turns speech into text in the settings, under Voice.";
const WAKING: &str = "Give me a second, I'm only just waking up.";
const NO_SOUND: &str = "Something's off with the microphone. The settings say what.";
const NOTHING: &str = "Didn't catch that.";
const ONE_SECOND: &str = "One sec.";
const NO_ANSWER: &str = "I can't get my head straight right now. The settings say why.";

#[derive(Debug, Default)]
pub(crate) struct State {
    ear: Option<Ear>,
    ask: Option<Ask>,
    /// The number of what is being spoken, and what is to be next ([`mind`]
    /// has it begin).
    speech: Option<u32>,
    next: Option<SharedString>,
    /// The talk that goes on, the last exchange last.
    pub(crate) talk: Vec<Exchange>,
    /// The end of the one before.
    earlier: Vec<Exchange>,
    /// What went wrong last, in more words than were spoken.
    pub(crate) trouble: Option<SharedString>,
    /// Whether the system gives the app her key; none until it told.
    pub(crate) key: Option<bool>,
    /// The number of the last question or speech. What is still told of one
    /// that is gone is not of the next.
    last: u32,
}

/// The microphone, open for her.
#[derive(Debug)]
struct Ear {
    capture: u32,
    stage: Stage,
    since: Millis,
}

/// A question her model has.
#[derive(Debug)]
struct Ask {
    number: u32,
    said: SharedString,
    since: Millis,
    /// She said that it takes a moment.
    told: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Exchange {
    pub(crate) at: Millis,
    pub(crate) asked: SharedString,
    pub(crate) said: SharedString,
}

/// What she does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The microphone is about to open.
    Opening,
    Listening,
    Thinking,
    Speaking,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Her key was pressed, or what stands for it.
    Pressed,
    /// She is to be quiet, whatever she does.
    Hushed,
    /// The question of this number was answered, or was not, and why.
    Answered(u32, Result<String, SharedString>),
    /// The speech of this number is over.
    Spoken(u32, Result<(), SharedString>),
    /// The system gives the app her key, or does not.
    KeyTold(bool),
    /// The talk is to be forgotten.
    Forgotten,
}

/// What the store is to have done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Order {
    Ask(Question),
    /// The speech of this number is to begin.
    Say(u32, SharedString),
    /// What she says is to end.
    Quiet,
    /// And what she thinks about too.
    Hush,
    Cue(Cue),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Question {
    pub(crate) number: u32,
    /// The model's selector; empty for the agent's own default.
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) prompt: String,
}

/// A short sound, for who does not look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cue {
    /// She listens from now on.
    Listens,
    /// She does no longer.
    Heard,
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Pressed => model.talk_to_capri(now).into(),
        Message::Hushed => model.hush_capri().into(),
        Message::Answered(number, answer) => model.capri_answered(now, number, answer),
        Message::Spoken(number, how) => {
            let capri = &mut model.capri;
            if capri.speech.take_if(|of| *of == number).is_none() {
                return Reach::Nothing.into();
            }
            if let Err(why) = how {
                capri.trouble = Some(why);
            }
            Reach::Model.into()
        }
        Message::KeyTold(given) => {
            model.capri.key = Some(given);
            Reach::Model.into()
        }
        Message::Forgotten => {
            model.capri.talk.clear();
            model.capri.earlier.clear();
            Reach::Model.into()
        }
    }
}

/// What holds whatever was done: she does nothing while she is turned off,
/// neither listens nor thinks without end, and says what waits to be said
/// once she can. None where nothing had to change.
pub(super) fn mind(model: &mut Model, now: Millis) -> Option<Vec<Effect>> {
    if model.capri.rests() {
        return None;
    }
    if !model.settings.capri.on {
        return Some(model.hush_capri());
    }
    let mut effects = Vec::new();
    let capri = &mut model.capri;
    let long = |ear: &Ear| ear.stage == Stage::Recording && now - ear.since >= MOST;
    if capri.ear.as_ref().is_some_and(long) {
        effects = capri.heard_enough();
    }
    if let Some(ask) = &mut capri.ask {
        let thinks = now - ask.since;
        if thinks >= GIVES_UP {
            effects = model.hush_capri();
            let why = "Her model did not answer in time.";
            model.capri.fails(why, NO_ANSWER);
        } else if thinks >= PATIENCE && !ask.told {
            ask.told = true;
            capri.next = Some(ONE_SECOND.into());
        }
    }
    let quiet = model.capri.ear.is_none() && model.voice.listens().is_none();
    let capri = &mut model.capri;
    if quiet
        && capri.speech.is_none()
        && let Some(next) = capri.next.take()
    {
        let number = capri.number();
        capri.speech = Some(number);
        effects.push(Effect::Capri(Order::Say(number, next)));
    }
    (!effects.is_empty()).then_some(effects)
}

impl State {
    /// She does nothing.
    pub(crate) fn rests(&self) -> bool {
        let silent = self.speech.is_none() && self.next.is_none();
        self.ear.is_none() && self.ask.is_none() && silent
    }

    /// Whether the capture of this number is hers.
    pub(super) fn hears(&self, capture: u32) -> bool {
        self.ear.as_ref().is_some_and(|ear| ear.capture == capture)
    }

    /// Closes the microphone and has what was said written down. Nothing was
    /// where it had not opened yet.
    pub(super) fn heard_enough(&mut self) -> Vec<Effect> {
        match self.ear.as_mut() {
            Some(ear) if ear.stage == Stage::Recording => {
                ear.stage = Stage::Finishing;
                let stop = voice::Order::Stop(ear.capture);
                vec![Effect::Voice(stop), Effect::Capri(Order::Cue(Cue::Heard))]
            }
            Some(ear) if ear.stage == Stage::Starting => {
                let drop = voice::Order::Drop(ear.capture);
                self.ear = None;
                vec![Effect::Voice(drop)]
            }
            _ => Vec::new(),
        }
    }

    fn number(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    /// Keeps `why`, and has her say it in her words.
    fn fails(&mut self, why: impl Into<SharedString>, says: &'static str) {
        self.trouble = Some(why.into());
        self.next = Some(says.into());
    }

    /// The microphone is a thread's from now on: she is done listening, and
    /// does not talk into it.
    pub(super) fn give_way(&mut self) -> Vec<Effect> {
        let mut effects = self.heard_enough();
        if self.speech.take().is_some() {
            effects.push(Effect::Capri(Order::Quiet));
        }
        effects
    }
}

impl Model {
    /// Listens to the user or, if she does, no longer.
    fn talk_to_capri(&mut self, now: Millis) -> Vec<Effect> {
        if !self.settings.capri.on {
            return Vec::new();
        }
        if let Some(ear) = &self.capri.ear {
            let too_soon = ear.stage == Stage::Starting;
            let effects = self.capri.heard_enough();
            if too_soon {
                self.capri.next = Some(TOO_SOON.into());
            }
            return effects;
        }
        let mut effects = self.hush_capri();
        self.capri.trouble = None;
        if let Some(why) = self.deaf() {
            self.capri.next = Some(why.into());
            return effects;
        }
        effects.extend(self.end_dictation());
        let capture = self.voice.number();
        self.capri.ear = Some(Ear {
            capture,
            stage: Stage::Starting,
            since: now,
        });
        let start = voice::Order::Start(capture, self.settings.voice.clone());
        effects.push(Effect::Voice(start));
        // While one speaks there is time to read what was said in a thread
        // before this run of the app.
        for thread in brief::unread(self, now) {
            effects.extend(self.read(thread));
        }
        effects
    }

    /// What she says where nothing can turn speech into text. As the app
    /// starts it is not known yet, and an engine that is not there would be
    /// downloaded if it was tried.
    fn deaf(&self) -> Option<&'static str> {
        match engines::in_use(self) {
            Some(engine) if engine.ready == Ready::Yes => None,
            None if self.voice.engines.asked == Asked::Waiting => Some(WAKING),
            _ => Some(NO_EARS),
        }
    }

    /// Ends all she does.
    fn hush_capri(&mut self) -> Vec<Effect> {
        let capri = &mut self.capri;
        let mut effects = Vec::new();
        if let Some(ear) = capri.ear.take() {
            effects.push(Effect::Voice(voice::Order::Drop(ear.capture)));
        }
        let thinks = capri.ask.take().is_some();
        capri.next = None;
        if capri.speech.take().is_some() || thinks {
            effects.push(Effect::Capri(Order::Hush));
        }
        effects
    }

    /// Takes in what is told of her capture.
    pub(super) fn capri_heard(&mut self, now: Millis, news: News) -> Outcome {
        let Some(ear) = &mut self.capri.ear else {
            return Reach::Nothing.into();
        };
        match news {
            News::Recording if ear.stage == Stage::Starting => {
                ear.stage = Stage::Recording;
                ear.since = now;
                vec![Effect::Capri(Order::Cue(Cue::Listens))].into()
            }
            News::Recording | News::Level(_) | News::Words(_) => Reach::Nothing.into(),
            News::Ended { words, error } => {
                self.capri.ear = None;
                let words = words.trim();
                match error {
                    _ if !words.is_empty() => {
                        return self.ask_capri(now, words.to_owned().into()).into();
                    }
                    Some(why) => self.capri.fails(why, NO_SOUND),
                    None => self.capri.next = Some(NOTHING.into()),
                }
                Reach::Model.into()
            }
        }
    }

    fn ask_capri(&mut self, now: Millis, said: SharedString) -> Vec<Effect> {
        let capri = &mut self.capri;
        let is_over = |last: &Exchange| now - last.at >= GOES_ON;
        if capri.talk.last().is_some_and(is_over) {
            capri.earlier = std::mem::take(&mut capri.talk);
            let many = capri.earlier.len().saturating_sub(OF_EARLIER);
            capri.earlier.drain(..many);
        }
        let number = capri.number();
        let model = model_of(&self.settings);
        let question = Question {
            number,
            // She is to be quick, and has nothing to work out.
            effort: catalog::effort_for(self, &model, Effort::Off),
            model,
            prompt: brief::prompt(self, now, &said),
        };
        self.capri.ask = Some(Ask {
            number,
            said,
            since: now,
            told: false,
        });
        vec![Effect::Capri(Order::Ask(question))]
    }

    fn capri_answered(
        &mut self,
        now: Millis,
        number: u32,
        answer: Result<String, SharedString>,
    ) -> Outcome {
        let capri = &mut self.capri;
        let Some(ask) = capri.ask.take_if(|ask| ask.number == number) else {
            return Reach::Nothing.into();
        };
        let said = match answer {
            Ok(answer) => brief::spoken(&answer),
            Err(why) => {
                capri.fails(why, NO_ANSWER);
                return Reach::Model.into();
            }
        };
        if said.is_empty() {
            capri.fails("Her model answered nothing.", NO_ANSWER);
            return Reach::Model.into();
        }
        let said = SharedString::from(said);
        let many = (capri.talk.len() + 1).saturating_sub(IN_MIND);
        capri.talk.drain(..many);
        capri.talk.push(Exchange {
            at: now,
            asked: ask.said,
            said: said.clone(),
        });
        // In place of what she was to say of its taking long.
        capri.next = Some(said);
        Reach::Model.into()
    }
}

// Selects.

/// The selector of the model she thinks with.
pub(crate) fn model_of(settings: &Settings) -> SharedString {
    let own = &settings.capri.model;
    if own.is_empty() {
        settings.default_profile().model.clone()
    } else {
        own.clone()
    }
}

pub(crate) fn phase(model: &Model) -> Option<Phase> {
    let capri = &model.capri;
    if let Some(ear) = &capri.ear {
        return Some(match ear.stage {
            Stage::Starting => Phase::Opening,
            Stage::Recording => Phase::Listening,
            Stage::Finishing => Phase::Thinking,
        });
    }
    if capri.speech.is_some() {
        return Some(Phase::Speaking);
    }
    capri.ask.is_some().then_some(Phase::Thinking)
}
