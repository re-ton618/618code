//! What she says, one thing after the other, and what comes of it: a message
//! goes out once it was read out, a yes counts once the user heard to what,
//! and what they did not hear they were not told.

use nsh_core::prelude::SharedString;

use super::errand::Errand;
use super::finished::{Finish, Untold};
use super::talk::{Went, Words};
use super::{NO_VOLUME, ONE_SECOND, Order, State, UNHEARD};
use crate::agent::Millis;
use crate::model::{Effect, Model, Outcome, Reach, news};

/// Something she is to say.
#[derive(Debug)]
pub(super) enum Say {
    Words(SharedString),
    /// What the user asked, and of which finished threads that tells.
    Answer(SharedString, Vec<Finish>),
    /// Whether she shall pass something on.
    Offer(SharedString),
    /// That it takes a moment.
    Moment,
    /// That she passes this on, which she does once she said it.
    Errand(Errand),
    Finished(Untold),
}

/// What is being spoken.
#[derive(Debug)]
pub(super) struct Speech {
    pub(super) number: u32,
    /// The app's volume was at 0 as it began.
    pub(super) mute: bool,
    pub(super) then: Then,
}

/// What comes of a speech, as it is heard or over.
#[derive(Debug)]
pub(super) enum Then {
    Nothing,
    /// Once it is over this goes out.
    PassesOn(Errand),
    /// Once it is over a yes is one.
    Offers,
    /// The user knows of these as they hear it. Only then it is in the talk,
    /// where that is told by herself.
    Tells(Untold, SharedString),
    Covers(Vec<Finish>),
}

impl State {
    /// What the user waits for comes first, what wants a yes after it, and
    /// what finished last.
    pub(super) fn is_next(&mut self, says: Say) {
        let is_offer = matches!(says, Say::Offer(_));
        let comes_after = |next: &Say| match next {
            Say::Finished(_) => true,
            Say::Offer(_) => !is_offer,
            _ => false,
        };
        let at = self.next.iter().position(comes_after);
        self.next.insert(at.unwrap_or(self.next.len()), says);
    }
}

impl Model {
    /// Has the next thing spoken that there is still a reason to say.
    pub(super) fn speak_next(&mut self, now: Millis) -> Vec<Effect> {
        while let Some(next) = self.capri.next.first() {
            // What the user asked comes first, and a thread that needs them.
            let thinks = self.capri.ask.is_some();
            let waits = match next {
                Say::Offer(_) => thinks,
                Say::Finished(_) => thinks || news::is_heard(self, now),
                _ => false,
            };
            if waits {
                break;
            }
            let (says, then) = match self.capri.next.remove(0) {
                Say::Words(says) => (says, Then::Nothing),
                Say::Answer(says, finished) => (says, Then::Covers(finished)),
                Say::Offer(says) => (says, Then::Offers),
                Say::Moment => (ONE_SECOND.into(), Then::Nothing),
                Say::Errand(errand) => (self.telling(&errand), Then::PassesOn(errand)),
                Say::Finished(untold) => {
                    let Some(says) = self.finished(&untold) else {
                        continue;
                    };
                    (says.clone(), Then::Tells(untold, says))
                }
            };
            // A yes to one thing is none to another.
            if let Some(offer) = &mut self.capri.offer {
                offer.heard = false;
            }
            let number = self.capri.number();
            self.capri.speech = Some(Speech {
                number,
                mute: self.settings.volume == 0,
                then,
            });
            return vec![Effect::Capri(Order::Say(number, says))];
        }
        Vec::new()
    }

    /// The user hears what she says from now on.
    fn is_heard(&mut self, now: Millis, then: Then) -> Outcome {
        match then {
            Then::Tells(untold, line) => {
                if let [(one, _)] = untold.threads[..] {
                    self.capri.finished = Some((one, now));
                }
                self.capri.talk.add(now, Words::Said(line));
                vec![Effect::SaveTalk].into()
            }
            Then::Covers(finished) => {
                self.covered(&finished);
                Reach::Nothing.into()
            }
            // That is done once it is over.
            then => {
                if let Some(speech) = &mut self.capri.speech {
                    speech.then = then;
                }
                Reach::Nothing.into()
            }
        }
    }

    /// The user heard all that she said.
    fn is_over(&mut self, now: Millis, then: Then) -> Outcome {
        match then {
            Then::PassesOn(errand) => self.pass_on(now, errand).into(),
            Then::Offers => {
                if let Some(offer) = &mut self.capri.offer {
                    offer.is_heard(now);
                }
                Reach::Model.into()
            }
            Then::Nothing => Reach::Model.into(),
            then => {
                let mut outcome = self.is_heard(now, then);
                outcome.reach = Reach::Model;
                outcome
            }
        }
    }

    /// The speech of this number begins to be heard.
    pub(super) fn sounds(&mut self, now: Millis, number: u32) -> Outcome {
        let speech = self.capri.speech.as_mut();
        let Some(speech) = speech.filter(|of| of.number == number) else {
            return Reach::Nothing.into();
        };
        let then = std::mem::replace(&mut speech.then, Then::Nothing);
        self.is_heard(now, then)
    }

    /// The speech of this number is over, or could not be heard.
    pub(super) fn spoken(
        &mut self,
        now: Millis,
        number: u32,
        how: Result<(), SharedString>,
    ) -> Outcome {
        let speech = self.capri.speech.take_if(|of| of.number == number);
        let Some(Speech { mute, then, .. }) = speech else {
            return Reach::Nothing.into();
        };
        let why = match how {
            Err(why) => Some(why),
            Ok(()) if mute || self.settings.volume == 0 => Some(NO_VOLUME.into()),
            Ok(()) => None,
        };
        let Some(why) = why else {
            return self.is_over(now, then);
        };
        // The user did not hear it.
        self.capri.trouble = Some(why);
        match then {
            Then::PassesOn(_) => {
                self.capri.talk.went(Went::No(UNHEARD.into()));
            }
            Then::Tells(untold, line) => {
                self.capri.talk.add(now, Words::Said(line));
                self.news.sounds_instead(&untold.threads);
            }
            Then::Nothing | Then::Offers | Then::Covers(_) => {}
        }
        vec![Effect::SaveTalk].into()
    }
}
