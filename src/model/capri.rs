//! Capri: whom the user asks, by voice and from anywhere, what the threads
//! are up to, and who tells it in a few spoken words. The one thing of hers
//! that reaches a thread is a message the user has her pass on ([`wish`] is
//! how the app knows that they do, and [`errand`] what comes of it).
//!
//! A press of her key begins to listen, the next one ends that, and what
//! was said goes to a model of its own with what the threads did lately
//! ([`brief`]). Her answer is spoken. A press while she thinks or talks cuts
//! her off and listens again. The user is likely to look at something else,
//! so what goes wrong is spoken too. While a thread's microphone is open she
//! waits with what she has to say, or it would be in what is written down.
//!
//! She speaks when spoken to. Only where the user turned that on does she
//! tell of threads that finished by herself ([`finished`]).
//!
//! She is one conversation that goes on, also in the next run of the app.
//! Each question has the threads as they are then, and of the talk the last
//! few exchanges in words, so it never grows too long. After
//! [`talk::GOES_ON`] without a word the next one begins anew, and has the
//! end of the last one to go back to. All of it is in [`talk`], which her
//! tab shows.
//!
//! What hears, thinks and speaks is behind the store ([`crate::omp::capri`]).

pub(crate) mod brief;
mod errand;
mod finished;
pub(crate) mod talk;
mod wish;

use nsh_core::prelude::SharedString;

pub(super) use self::finished::Finish;

use self::errand::{Errand, Heard, OnWay};
use self::finished::Untold;
use self::talk::{Talk, Went, Words};
use self::wish::Open;

use super::catalog::{self, Asked};
use super::settings::{Profile, Settings};
use super::voice::engines::{self, Ready};
use super::voice::{self, News, Stage};
use super::{Effect, Millis, Model, Outcome, Reach, ThreadId};
use crate::agent::{Agent, Effort};

/// Her key, the system's: it is heard whichever app has the keyboard.
pub(crate) const KEY: &str = "alt+`";
/// The longest one question is listened to: a key that was forgotten is not
/// to have a whole evening written down.
pub(crate) const MOST: Millis = 60_000;
/// How long she thinks before she says that she does.
pub(crate) const PATIENCE: Millis = 4_000;
/// How long until she gives up on her model.
pub(crate) const GIVES_UP: Millis = 45_000;

const TOO_SOON: &str = "Hang on, I wasn't listening yet. Go again.";
const NO_EARS: &str =
    "I can't hear you yet. Pick what turns speech into text in the settings, under Voice.";
const WAKING: &str = "Give me a second, I'm only just waking up.";
const NO_SOUND: &str = "Something's off with the microphone. My tab says what.";
const NOTHING: &str = "Didn't catch that.";
const ONE_SECOND: &str = "One sec.";
const NO_ANSWER: &str = "I can't get my head straight right now. My tab says why.";
/// Why a message was not passed on.
const STOPPED: &str = "You stopped it";
const UNHEARD: &str = "She could not say it to you first";
const TOO_QUICK: &str = "Not sent: you cut her off before she knew what to";
const NO_VOLUME: &str = "The app's volume is at 0, so you cannot hear her";

#[derive(Debug, Default)]
pub(crate) struct State {
    ear: Option<Ear>,
    ask: Option<Ask>,
    speech: Option<Speech>,
    /// What is to be spoken after that ([`mind`] has it begin).
    next: Vec<Say>,
    /// What was passed on and is not said in its thread yet.
    on_way: Vec<OnWay>,
    pub(crate) talk: Talk,
    /// What she asked of a wish of the user's, and when.
    open: Option<(Open, Millis)>,
    /// The thread they spoke of last, and when.
    about: Option<(ThreadId, Millis)>,
    /// What went wrong last with the microphone or her voice, in more words
    /// than were spoken.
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

/// Something her model is asked.
#[derive(Debug)]
struct Ask {
    number: u32,
    since: Millis,
    /// She said that it takes a moment.
    told: bool,
    about: About,
}

#[derive(Debug)]
enum About {
    /// What the user wants to know, and what was finished as they asked.
    Question(Vec<Finish>),
    /// Whether the user has her pass a message on.
    Wish(Heard),
    /// What there is to say of threads that finished.
    Finished(Vec<Finish>),
}

/// Something she is to say.
#[derive(Debug)]
enum Say {
    Words(SharedString),
    /// That it takes a moment.
    Moment,
    /// That she passes this on, which she does once she said it.
    Errand(Errand),
    Finished(Untold),
}

/// What is being spoken.
#[derive(Debug)]
struct Speech {
    number: u32,
    /// What is done once that is over.
    errand: Option<Errand>,
    /// The app's volume was at 0 as it began.
    mute: bool,
    /// What it tells of finished threads and in what words, until the user
    /// hears it: only then it is said.
    untold: Option<(Untold, SharedString)>,
}

/// What she does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The microphone is about to open.
    Opening,
    Listening,
    Thinking,
    Speaking,
    /// She says what she is about to pass on.
    Telling,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Her key was pressed, or what stands for it.
    Pressed,
    /// She is to be quiet, whatever she does.
    Hushed,
    /// The question of this number was answered, or was not, and why.
    Answered(u32, Result<String, SharedString>),
    /// The speech of this number is heard from now on.
    Sounds(u32),
    /// The speech of this number is over.
    Spoken(u32, Result<(), SharedString>),
    /// The system gives the app her key, or does not.
    KeyTold(bool),
    /// All that was said is to be forgotten.
    Forgotten,
    /// Her tab was scrolled: the number of the entry at its top, or none at
    /// its end.
    Scrolled(Option<u32>),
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
        Message::Hushed => {
            // What she tells of finished threads is what they do not want to
            // hear, or not yet.
            let tells = |of: &Speech| of.untold.is_some();
            let is_that =
                model.capri.thinks_of_finished() || model.capri.speech.as_ref().is_some_and(tells);
            let kept = model.capri.keep_untold();
            let effects = model.hush_capri(now);
            if !is_that {
                model
                    .capri
                    .next
                    .extend(kept.said.into_iter().map(Say::Finished));
            }
            effects.into()
        }
        Message::Answered(number, answer) => model.capri_answered(now, number, answer),
        Message::Sounds(number) => {
            let capri = &mut model.capri;
            let speech = capri.speech.as_mut().filter(|of| of.number == number);
            let Some((_, line)) = speech.and_then(|speech| speech.untold.take()) else {
                return Reach::Nothing.into();
            };
            capri.talk.add(now, Words::Said(line));
            vec![Effect::SaveTalk].into()
        }
        Message::Spoken(number, how) => {
            let capri = &mut model.capri;
            let Some(speech) = capri.speech.take_if(|of| of.number == number) else {
                return Reach::Nothing.into();
            };
            let mut effects = Vec::new();
            if let Some((untold, line)) = speech.untold {
                capri.talk.add(now, Words::Said(line));
                effects.push(Effect::SaveTalk);
                if how.is_err() {
                    model.news.sounds_instead(&untold.threads);
                }
            }
            let mute = speech.mute || model.settings.volume == 0;
            match (how, speech.errand) {
                (Ok(()), Some(errand)) if !mute => effects.extend(model.pass_on(now, errand)),
                (Ok(()), None) if effects.is_empty() => return Reach::Model.into(),
                (Ok(()), None) => {}
                // The user did not hear what it was going to be.
                (how, errand) => {
                    let why = how.err().unwrap_or_else(|| NO_VOLUME.into());
                    model.capri.trouble = Some(why);
                    if errand.is_some() {
                        model.capri.talk.went(Went::No(UNHEARD.into()));
                    }
                    effects.push(Effect::SaveTalk);
                }
            }
            effects.into()
        }
        Message::KeyTold(given) => {
            model.capri.key = Some(given);
            Reach::Model.into()
        }
        Message::Forgotten => {
            // An answer to what is forgotten would be one to nothing.
            let mut effects = model.hush_capri(now);
            model.capri.talk.forget();
            model.capri.on_way.clear();
            model.capri.open = None;
            model.capri.about = None;
            effects.push(Effect::SaveTalk);
            effects.into()
        }
        Message::Scrolled(top) => {
            model.capri.talk.top = top;
            Reach::Nothing.into()
        }
    }
}

/// What holds whatever was done: she does nothing while she is turned off,
/// neither listens nor thinks without end, and says what waits to be said
/// once she can. None where nothing had to change.
pub(super) fn mind(model: &mut Model, now: Millis) -> Option<Vec<Effect>> {
    let mut effects = Vec::new();
    if model.follow_errands() {
        effects.push(Effect::SaveTalk);
    }
    if model.capri.rests() {
        return (!effects.is_empty()).then_some(effects);
    }
    if !model.settings.capri.on || !model.settings.capri.tells {
        // What finished is to be heard all the same.
        effects.extend(model.capri.drop_untold(&mut model.news));
    }
    if !model.settings.capri.on {
        effects.extend(model.hush_capri(now));
        return Some(effects);
    }
    let capri = &mut model.capri;
    let long = |ear: &Ear| ear.stage == Stage::Recording && now - ear.since >= MOST;
    if capri.ear.as_ref().is_some_and(long) {
        effects.extend(capri.heard_enough());
    }
    let short = |ask: &mut Ask| {
        matches!(ask.about, About::Finished(_)) && now - ask.since >= finished::WORDS
    };
    if let Some(ask) = capri.ask.take_if(short) {
        effects.push(Effect::Capri(Order::Hush));
        if let About::Finished(threads) = ask.about {
            model.finished_words(threads, SharedString::default());
        }
    } else if let Some(ask) = &mut capri.ask {
        let thinks = now - ask.since;
        if thinks >= GIVES_UP {
            effects.extend(model.stop_all());
            effects.push(Effect::SaveTalk);
            let why = "Her model did not answer in time.";
            model.capri.answers_not(now, why.into());
        } else if thinks >= PATIENCE && !ask.told && !matches!(ask.about, About::Finished(_)) {
            ask.told = true;
            capri.is_next(Say::Moment);
        }
    }
    let quiet = model.capri.ear.is_none() && model.voice.listens().is_none();
    if quiet && model.capri.speech.is_none() {
        effects.extend(model.speak_next(now));
    }
    (!effects.is_empty()).then_some(effects)
}

impl State {
    /// She does nothing.
    pub(crate) fn rests(&self) -> bool {
        let silent = self.speech.is_none() && self.next.is_empty();
        self.ear.is_none() && self.ask.is_none() && silent
    }

    /// Whether a sound of the news may be made: she is not heard, listens to
    /// nobody and works at nothing the user waits for.
    pub(super) fn lets_sound(&self) -> bool {
        let is_finished = |next: &Say| matches!(next, Say::Finished(_));
        let waits = self.ask.is_some() && !self.thinks_of_finished();
        self.ear.is_none() && self.speech.is_none() && !waits && self.next.iter().all(is_finished)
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

    /// Her model had no answer, and why. She says so in her words.
    fn answers_not(&mut self, now: Millis, why: SharedString) {
        self.talk.add(now, Words::Failed(why));
        self.answers(NO_ANSWER.into());
    }

    /// She has an answer.
    fn answers(&mut self, says: SharedString) {
        self.next.retain(|next| !matches!(next, Say::Moment));
        self.is_next(Say::Words(says));
    }

    /// What the user waits for comes before what finished.
    fn is_next(&mut self, says: Say) {
        let is_finished = |next: &Say| matches!(next, Say::Finished(_));
        let at = self.next.iter().position(is_finished);
        self.next.insert(at.unwrap_or(self.next.len()), says);
    }

    /// The same where it is a part of the talk.
    fn says(&mut self, now: Millis, says: SharedString) {
        self.talk.add(now, Words::Said(says.clone()));
        self.answers(says);
    }

    /// The microphone is a thread's from now on: she is done listening, and
    /// does not talk into it.
    pub(super) fn give_way(&mut self) -> Vec<Effect> {
        let mut effects = self.heard_enough();
        if let Some(speech) = self.speech.take() {
            effects.push(Effect::Capri(Order::Quiet));
            // She says it again after that, or it would not go.
            if let Some(errand) = speech.errand {
                self.next.insert(0, Say::Errand(errand));
            } else if let Some((untold, _)) = speech.untold {
                self.next.push(Say::Finished(untold));
            }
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
                self.capri.answers(TOO_SOON.into());
            }
            return effects;
        }
        // The user did not know that she was about to tell of these.
        let kept = self.capri.keep_untold();
        let mut effects = self.hush_capri(now);
        self.news.tell_again(&kept.unsaid);
        let said = kept.said.into_iter().map(Say::Finished);
        self.capri.next.extend(said);
        self.capri.trouble = None;
        if let Some(why) = self.deaf() {
            self.capri.answers(why.into());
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
    fn hush_capri(&mut self, now: Millis) -> Vec<Effect> {
        let ask = self.capri.ask.as_ref().map(|ask| &ask.about);
        let is_wish = matches!(ask, Some(About::Wish(_)));
        let mut effects = self.stop_all();
        if is_wish {
            // What the user wanted sent is not, and nothing else tells.
            self.capri.talk.add(now, Words::Dropped(TOO_QUICK.into()));
            effects.push(Effect::SaveTalk);
        }
        effects
    }

    /// The same, where the user is told of it anyway.
    fn stop_all(&mut self) -> Vec<Effect> {
        let capri = &mut self.capri;
        let mut effects = Vec::new();
        if let Some(ear) = capri.ear.take() {
            effects.push(Effect::Voice(voice::Order::Drop(ear.capture)));
        }
        let thinks = capri.ask.take().is_some();
        let speech = capri.speech.take();
        if speech.is_some() || thinks {
            effects.push(Effect::Capri(Order::Hush));
        }
        let waits = std::mem::take(&mut capri.next);
        let is_errand = |next: &Say| matches!(next, Say::Errand(_));
        if speech.is_some_and(|of| of.errand.is_some()) || waits.iter().any(is_errand) {
            capri.talk.went(Went::No(STOPPED.into()));
            effects.push(Effect::SaveTalk);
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
                    Some(why) => {
                        self.capri.trouble = Some(why.into());
                        self.capri.answers(NO_SOUND.into());
                    }
                    None => self.capri.answers(NOTHING.into()),
                }
                Reach::Model.into()
            }
        }
    }

    /// The user said this to her.
    fn ask_capri(&mut self, now: Millis, said: SharedString) -> Vec<Effect> {
        self.capri.talk.add(now, Words::Asked(said.clone()));
        let mut effects = self
            .ask_for_wish(now, &said)
            .unwrap_or_else(|| self.ask_question(now, &said, false));
        effects.push(Effect::SaveTalk);
        effects
    }

    /// Asks her model what the user wants to know. She may be `telling` a
    /// thread something, which they said with it.
    fn ask_question(&mut self, now: Millis, said: &SharedString, telling: bool) -> Vec<Effect> {
        if !telling {
            self.follow_talk(now, said);
        }
        let prompt = brief::prompt(self, now, said, telling);
        self.think(now, About::Question(self.all_finished()), prompt)
    }

    fn think(&mut self, now: Millis, about: About, prompt: String) -> Vec<Effect> {
        let number = self.capri.number();
        let model = model_of(self);
        let question = Question {
            number,
            // She is to be quick, and has nothing to work out.
            effort: catalog::effort_for(self, Agent::OF_THE_APP, &model, Effort::Off),
            model,
            prompt,
        };
        self.capri.ask = Some(Ask {
            number,
            since: now,
            told: false,
            about,
        });
        vec![Effect::Capri(Order::Ask(question))]
    }

    /// Has the next thing spoken that there is still a reason to say.
    fn speak_next(&mut self, now: Millis) -> Vec<Effect> {
        while let Some(next) = self.capri.next.first() {
            // What the user asked comes first, and a thread that needs them.
            let is_finished = matches!(next, Say::Finished(_));
            if is_finished && (self.capri.ask.is_some() || self.news.is_heard(now)) {
                break;
            }
            let (mut errand, mut untold) = (None, None);
            let says = match self.capri.next.remove(0) {
                Say::Words(says) => says,
                Say::Moment => ONE_SECOND.into(),
                Say::Errand(of) => {
                    let says = self.telling(&of);
                    errand = Some(of);
                    says
                }
                Say::Finished(of) => {
                    let Some(says) = self.finished(now, &of) else {
                        continue;
                    };
                    untold = Some((of, says.clone()));
                    says
                }
            };
            let number = self.capri.number();
            self.capri.speech = Some(Speech {
                number,
                errand,
                mute: self.settings.volume == 0,
                untold,
            });
            return vec![Effect::Capri(Order::Say(number, says))];
        }
        Vec::new()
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
        let mut effects = vec![Effect::SaveTalk];
        match (ask.about, answer) {
            (About::Finished(threads), answer) => {
                self.finished_words(threads, answer.unwrap_or_default().into());
            }
            (_, Err(why)) => capri.answers_not(now, why),
            (About::Wish(heard), Ok(form)) => effects.extend(self.wished(now, heard, &form)),
            (About::Question(finished), Ok(answer)) => {
                match SharedString::from(brief::spoken(&answer)) {
                    said if said.is_empty() => {
                        capri.answers_not(now, "Her model answered nothing.".into());
                    }
                    said => {
                        let mut says = said.clone();
                        if capri.talk.is_to_hear_of_dropped() {
                            says = format!("{} {said}", errand::NOT_THE_LAST).into();
                        }
                        capri.says(now, says);
                        self.covered(&said, finished);
                    }
                }
            }
        }
        effects.into()
    }
}

// Selects.

/// The selector of the model she thinks with: her own, a profile's, or what
/// her agent begins with; empty while that is not known.
pub(crate) fn model_of(model: &Model) -> SharedString {
    let own = Some(&model.settings.capri.model);
    let lent = lends(&model.settings).map(|of| &of.model);
    let default = &model.offers.of(Agent::OF_THE_APP).catalog.default;
    let first = default.as_ref().map(|(selector, _)| selector);
    let mut all = [own, lent, first].into_iter().flatten();
    all.find(|of| !of.is_empty()).cloned().unwrap_or_default()
}

/// The profile whose model she thinks with where none was chosen for her: the
/// default one or, where that is another agent's, whose models she cannot
/// have, the first of hers.
pub(crate) fn lends(settings: &Settings) -> Option<&Profile> {
    let default = [settings.default_profile()].into_iter();
    let mut all = default.chain(&settings.profiles);
    all.find(|of| of.agent == Agent::OF_THE_APP)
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
    if let Some(speech) = &capri.speech {
        return Some(match speech.errand {
            Some(_) => Phase::Telling,
            None => Phase::Speaking,
        });
    }
    capri.ask.is_some().then_some(Phase::Thinking)
}
