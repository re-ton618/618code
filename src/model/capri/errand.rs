//! What Capri passes on to a thread for the user. That it is their wish, and
//! which thread and words they mean, is settled in [`super::wish`]. Here it
//! is told, and done.
//!
//! She says what she is about to send, and to which thread. It goes out as
//! she has said that, and not before: a user who looks at something else has
//! this moment to stop it, by the key that cuts her off. So what they could
//! not hear is not sent either.
//!
//! That is so for a thread the user named as they said it. Any other she only
//! takes to be meant, as with "tell it to commit": there she asks if she shall
//! ([`Offer`]). A yes and no more, said once they heard all of that, sends
//! just this; her model is not asked again. Anything else drops it, and is
//! heard like any question.
//!
//! It goes the way of the message box ([`Model::write_to`]): into the turn that
//! runs or after it, as Settings has it. Not to a thread that waits for the
//! user, which would take it for the answer, nor to an archived one; and one
//! at a time, as the turn it is a part of has to end first ([`refusal`]).
//! That is looked at as she is told and once more as it goes. One that waits
//! in the thread for the turn to end may still come back from there, and the
//! agent may refuse one, so each is followed for as long as that can be
//! ([`Model::follow_errands`]).

use std::fmt::Write;

use nsh_core::prelude::SharedString;

use super::speech::Say;
use super::talk::{Went, Words};
use super::wish::{self, Before, Form, Listed, Open, Tells};
use super::{About, Beside, brief};
use crate::agent::Millis;
use crate::model::outside::{self, Closed};
use crate::model::steering::Way;
use crate::model::thread::Draft;
use crate::model::{Effect, Model, Thread, ThreadId, select};

/// The most threads that are told of in the form, the last used first, and
/// how long one that is archived is.
const THREADS: usize = 40;
const LATELY: Millis = 12 * 60 * 60_000;
/// How long she waits for the answer to what she asked of a wish.
const OPEN: Millis = 2 * 60_000;
/// How long what was said may tell what "it" is, and the most of it.
const SPOKE_OF: Millis = 10 * 60_000;
const BEFORE: usize = 4;
/// The most threads she names as she asks which.
const NAMED: usize = 3;
/// The most words of a title she says whole, and how many of a longer one: it
/// is often a whole first message.
const WHOLE_TITLE: usize = 5;
const TITLE_BEGINS: usize = 4;

const WHICH: &str = "Which thread do you mean?";
const ONE_AT_A_TIME: &str = "One thread at a time. Give me the first one again.";
const NO_IFS: &str = "That hangs on an if, and I can't wait for one. Tell me when it's time.";
pub(super) const NOT_THE_LAST: &str = "The one before didn't go out, you cut me off.";
pub(super) const NOTHING_WENT: &str = "Nothing went out.";
/// Of a message that went to a thread at its spending limit.
const AT_ITS_LIMIT: &str = "It's at its spending limit, so that waits until you raise it.";
/// Why one that was given to a thread did not go.
const GONE: &str = "The thread is gone";
const IS_BACK: &str = "It came back, and is in the thread's message box";
const TAKEN_BACK: &str = "You took it back";
const NOT_TAKEN: &str = "The agent did not take it";
/// What she says as the user said yes.
const PASSED_ON: &str = "Passed on.";
const NOT_YOURS: &str = "I'd be putting words in your mouth there. Say it again, a bit plainer?";

/// A message that she is about to pass on.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Errand {
    pub(super) thread: ThreadId,
    pub(super) words: SharedString,
    /// The one before it did not go, as the user was too quick with this one
    /// or did not want it. They are to know which.
    after_stopped: bool,
}

/// A message that she asked to be allowed to pass on.
#[derive(Debug)]
pub(super) struct Offer {
    errand: Errand,
    /// When she did.
    at: Millis,
    /// The user heard all of it, and nothing of hers since.
    pub(super) heard: bool,
}

impl Offer {
    pub(super) fn is_heard(&mut self, now: Millis) {
        (self.at, self.heard) = (now, true);
    }
}

/// What the user wants passed on.
struct Wish {
    thread: ThreadId,
    message: String,
    /// Their words that it is made of, and all they said about it.
    source: String,
    all: String,
    /// They named the thread, and nothing is in doubt.
    is_sure: bool,
}

/// A message that a thread was given, and that is not said there yet.
#[derive(Debug)]
pub(super) struct OnWay {
    thread: ThreadId,
    /// Its entry in the talk, and what that says of it.
    number: u32,
    went: Went,
    words: SharedString,
    /// How many of hers were said in the thread before it.
    sent: usize,
}

/// Why a thread takes no message of hers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Closed(Closed),
    /// It is still at the last one.
    Busy,
}

/// Words the user said, as a wish may be in them.
#[derive(Debug)]
pub(super) struct Heard {
    pub(super) said: SharedString,
    /// The threads as they were told of in the form.
    threads: Vec<ThreadId>,
    open: Option<Open>,
}

impl Model {
    /// Has her model fill in the form, where what the user `said` may be a
    /// wish or the rest of one.
    pub(super) fn ask_for_wish(&mut self, now: Millis, said: &SharedString) -> Option<Vec<Effect>> {
        let open = self.capri.open.take();
        let open = open.filter(|(open, at)| {
            let are_there = open.threads.iter().all(|id| self.threads.contains_key(id));
            // What to say to one is no question about another.
            let of_another = || open.what && wish::asks_of_another(said, &listed(self, now), open);
            let is_another = || wish::is_another(said, open) || of_another();
            are_there && now - at < OPEN && !is_another()
        });
        if open.is_none() && wish::tells(said).is_none() {
            return None;
        }
        let open = open.map(|(open, _)| open);
        let threads = listed(self, now);
        let prompt = wish::prompt(said, &threads, open.as_ref(), &self.before(now));
        let heard = Heard {
            said: said.clone(),
            threads: threads.iter().map(|of| of.id).collect(),
            open,
        };
        Some(self.think(now, About::Wish(heard), prompt))
    }

    /// The form came back.
    pub(super) fn wished(&mut self, now: Millis, heard: Heard, answer: &str) -> Vec<Effect> {
        let Heard {
            said,
            threads,
            open,
        } = heard;
        let (places, doubts, asks, message) = match wish::read(answer, threads.len()) {
            Form::No => {
                let beside = match open.is_none() && wish::sounds_like_one(&said) {
                    true => Beside::Unsent,
                    false => Beside::Nothing,
                };
                return self.ask_question(now, &said, beside);
            }
            Form::Several => {
                self.capri.says(now, ONE_AT_A_TIME.into());
                return Vec::new();
            }
            Form::Wish {
                threads,
                doubts,
                asks,
                message,
            } => (threads, doubts, asks, message),
        };
        // As they are now: one may be gone since.
        let mut now_listed = listed(self, now);
        now_listed.retain(|of| threads.contains(&of.id));
        let picked = places.into_iter().map(|at| threads[at]);
        let picked: Vec<_> = picked
            .filter(|id| now_listed.iter().any(|of| of.id == *id))
            .collect();
        let named = wish::named(&said, &message, &now_listed, open.as_ref());
        // Her model and the user's words have to agree on it, with no doubt.
        let is_sure = named.len() == 1
            && named == picked
            && !doubts
            && wish::tells(&said) != Some(Tells::Perhaps);
        let placed = open.as_ref().filter(|open| !open.what);
        let placed = placed.and_then(|open| wish::placed(&said, open));
        let mut may_be: Vec<_> = picked.into_iter().chain(named).chain(placed).collect();
        may_be.sort();
        may_be.dedup();
        let all = match &open {
            Some(open) => format!("{} {said}", open.said),
            None => said.to_string(),
        };
        if let [thread] = may_be[..] {
            let title = &self.threads[&thread].title;
            let source = wish::source(&said, open.as_ref(), &message, title);
            if open.is_some() && source != *said && wish::has_more(&message, &said, title) {
                self.capri.says(now, NOT_YOURS.into());
                return Vec::new();
            }
            let wish = Wish {
                thread,
                message,
                source,
                all,
                is_sure,
            };
            return self.wish_for(now, wish, &said, asks);
        }
        let says = self.which(&may_be);
        self.ask_back(now, all, may_be, false, says);
        Vec::new()
    }

    /// Passes it on, or says why not. What the user asked with it is answered
    /// either way.
    fn wish_for(
        &mut self,
        now: Millis,
        wish: Wish,
        said: &SharedString,
        asks: bool,
    ) -> Vec<Effect> {
        let Wish {
            thread,
            message,
            source,
            all,
            is_sure,
        } = wish;
        let name = name(self, thread);
        if let Some(why) = refusal(self, thread) {
            self.capri
                .says(now, brief::sentence(&why.spoken(&name)).into());
        } else if message.is_empty() {
            let says = format!("Tell {name} what?");
            self.ask_back(now, all, vec![thread], true, says);
            return Vec::new();
        } else if wish::is_short_of_an_if(&message, &source) {
            self.capri.says(now, NO_IFS.into());
        } else if !wish::is_theirs(&message, &source, &self.threads[&thread].title) {
            self.capri.says(now, NOT_YOURS.into());
        } else {
            let errand = Errand {
                thread,
                words: message.into(),
                after_stopped: self.capri.talk.was_stopped(),
            };
            if is_sure {
                self.is_told(now, &errand);
                self.capri.next.retain(|next| !matches!(next, Say::Moment));
                self.capri.is_next(Say::Errand(errand));
            } else {
                self.offer(now, errand);
            }
        }
        if asks {
            return self.ask_question(now, said, Beside::Told);
        }
        Vec::new()
    }

    /// The talk has the message, which is about to go.
    fn is_told(&mut self, now: Millis, errand: &Errand) {
        let Errand { thread, words, .. } = errand;
        let title = &self.threads[thread].title;
        let to = format!("{title} \u{b7} {}", select::works_in(self, *thread).0);
        self.capri.talk.add(
            now,
            Words::Told {
                to: to.into(),
                words: words.clone(),
                went: Went::Soon,
            },
        );
    }

    /// She asks if she shall pass it on.
    fn offer(&mut self, now: Millis, errand: Errand) {
        let name = name(self, errand.thread);
        let mut says = format!("To {name}: {} Shall I?", ended(&errand.words));
        if errand.after_stopped {
            says = format!("{NOT_THE_LAST} {says}");
        }
        let says = SharedString::from(says);
        self.capri.talk.add(now, Words::Checks(says.clone()));
        self.capri.next.retain(|next| !matches!(next, Say::Moment));
        self.capri.is_next(Say::Offer(says));
        self.capri.offer = Some(Offer {
            errand,
            at: now,
            heard: false,
        });
    }

    /// Takes a yes to what she asked, if that is one: what is done then.
    pub(super) fn agreed(&mut self, now: Millis, said: &str) -> Option<Vec<Effect>> {
        // Whatever it is, what she asked is over with it.
        let offer = self.capri.offer.take()?;
        if now - offer.at >= OPEN || !wish::is_yes(said) {
            return None;
        }
        let Offer { errand, heard, .. } = offer;
        if !self.threads.contains_key(&errand.thread) {
            return None;
        }
        if !heard {
            self.offer(now, errand);
            return Some(Vec::new());
        }
        self.is_told(now, &errand);
        let thread = errand.thread;
        if refused(self, thread).is_none() {
            let is_at_limit = self.threads[&thread].is_at_limit();
            let says = if is_at_limit { AT_ITS_LIMIT } else { PASSED_ON };
            self.capri.answers(says.into());
        }
        Some(self.pass_on(now, errand))
    }

    /// She asks which thread the user means, or `what` to say to it.
    fn ask_back(
        &mut self,
        now: Millis,
        said: String,
        threads: Vec<ThreadId>,
        what: bool,
        says: String,
    ) {
        let open = Open {
            said,
            read_out: !what && threads.len() <= NAMED,
            threads,
            what,
        };
        self.capri.open = Some((open, now));
        self.capri.talk.add(now, Words::Checks(says.clone().into()));
        self.capri.answers(says.into());
    }

    fn which(&self, threads: &[ThreadId]) -> String {
        let project = |id: &ThreadId| select::works_in(self, *id).0;
        match threads {
            [] => WHICH.to_owned(),
            [first, rest @ ..] if threads.len() > NAMED => {
                let of = project(first);
                if rest.iter().all(|other| project(other) == of) {
                    format!(
                        "Which one? {} has {} of them.",
                        brief::sentence(&of),
                        threads.len()
                    )
                } else {
                    WHICH.to_owned()
                }
            }
            some => {
                let names: Vec<_> = some.iter().map(|id| name(self, *id)).collect();
                let is_twice = |name: &String| names.iter().filter(|of| *of == name).count() > 1;
                let name = |(id, name): (&ThreadId, &String)| {
                    if is_twice(name) {
                        let status = select::status(self, *id).label().to_lowercase();
                        format!("{name}, the one that's {status}")
                    } else {
                        name.clone()
                    }
                };
                let names: Vec<_> = some.iter().zip(&names).map(name).collect();
                format!("Which one: {}?", names.join(", or "))
            }
        }
    }

    /// What she says as she passes the message on: all of it, however long.
    /// The user can only stop what they heard.
    pub(super) fn telling(&self, errand: &Errand) -> SharedString {
        let Errand { thread, words, .. } = errand;
        let mut says = format!("Telling {}: {}", name(self, *thread), ended(words));
        if self.threads.get(thread).is_some_and(Thread::is_at_limit) {
            let _ = write!(says, " {AT_ITS_LIMIT}");
        }
        if errand.after_stopped {
            let _ = write!(says, " {NOT_THE_LAST}");
        }
        says.into()
    }

    /// She has said it, and nobody stopped her: it goes.
    pub(super) fn pass_on(&mut self, now: Millis, errand: Errand) -> Vec<Effect> {
        let Errand { thread, words, .. } = errand;
        let mut effects = vec![Effect::SaveTalk];
        if let Some(says) = refused(self, thread) {
            self.capri.talk.went(Went::No(says.clone().into()));
            let says = format!("That didn't go out. {says}");
            self.capri.answers(says.into());
            return effects;
        }
        let number = self.capri.talk.went(Went::Waits);
        let sent = |of: &Self| of.threads.get(&thread).map_or(0, |of| of.passed_on.len());
        if let Some(number) = number {
            self.capri.on_way.push(OnWay {
                thread,
                number,
                went: Went::Waits,
                words: words.clone(),
                sent: sent(self),
            });
        }
        let draft = Draft {
            text: words.to_string(),
            through_capri: true,
            ..Draft::default()
        };
        effects.extend(self.write_to(now, thread, draft, Way::Set));
        self.follow_errands();
        effects
    }

    /// Looks at the messages that were given to a thread, for as long as their
    /// fate may change: until the turn is over that they are said in, or they
    /// will not be. True where one's did.
    pub(super) fn follow_errands(&mut self) -> bool {
        if self.capri.on_way.is_empty() {
            return false;
        }
        let threads = &self.threads;
        let talk = &mut self.capri.talk;
        let mut changed = false;
        self.capri.on_way.retain_mut(|of| {
            let (went, is_over) = of.went(threads.get(&of.thread));
            if went != of.went {
                of.went = went.clone();
                talk.came_to(of.number, went);
                changed = true;
            }
            !is_over
        });
        changed
    }

    /// What was said of late that "it" may be about.
    fn before(&self, now: Millis) -> Vec<Before> {
        let asked = self.capri.talk.asked_since(now - SPOKE_OF);
        let mut before: Vec<_> = asked.map(|(at, said)| (at, Before::Asked(said))).collect();
        if let Some((thread, at)) = self.capri.finished.filter(|(_, at)| now - at < SPOKE_OF) {
            let after = before.partition_point(|(asked, _)| *asked <= at);
            before.insert(after, (at, Before::Finished(thread)));
        }
        let from = before.len().saturating_sub(BEFORE);
        before.drain(from..).map(|(_, of)| of).collect()
    }
}

impl OnWay {
    /// What became of it, and whether that is so for good.
    fn went(&self, thread: Option<&Thread>) -> (Went, bool) {
        let Some(thread) = thread else {
            return (Went::No(GONE.into()), true);
        };
        if thread.passed_on.len() > self.sent {
            // The agent may refuse it yet.
            return (Went::Yes, !thread.status.in_turn());
        }
        let refused = thread.not_taken.as_ref();
        if refused.is_some_and(|draft| draft.through_capri) {
            // It is told next if that is as it costs too much, and waits then.
            return (Went::No(NOT_TAKEN.into()), !thread.status.in_turn());
        }
        if thread.keeps_one_of_hers() {
            return (Went::Waits, false);
        }
        let is_back = thread.desk.draft.text.contains(&*self.words);
        let why = if is_back { IS_BACK } else { TAKEN_BACK };
        (Went::No(why.into()), true)
    }
}

impl Refusal {
    fn spoken(self, name: &str) -> String {
        match self {
            Self::Closed(Closed::Archived) => {
                format!("{name} is archived. Restore it first, then I can tell it.")
            }
            Self::Closed(Closed::Approval) => {
                format!("{name} is waiting for you to allow something. That one's yours.")
            }
            Self::Closed(Closed::Answer) => {
                format!("{name} is waiting for your answer. That one's yours to give.")
            }
            Self::Busy => {
                format!("{name} is still on the last thing I told it. Let it finish first.")
            }
        }
    }
}

/// Why the thread cannot be told anything now, in her words.
fn refused(model: &Model, id: ThreadId) -> Option<String> {
    if !model.threads.contains_key(&id) {
        return Some(GONE.to_owned());
    }
    let why = refusal(model, id)?;
    Some(brief::sentence(&why.spoken(&name(model, id))))
}

/// The message as a sentence that is over.
fn ended(words: &str) -> String {
    let is_over = words.ends_with(['.', '!', '?']);
    format!("{words}{}", if is_over { "" } else { "." })
}

fn refusal(model: &Model, id: ThreadId) -> Option<Refusal> {
    let thread = model.threads.get(&id)?;
    let busy = || thread.has_one_of_hers().then_some(Refusal::Busy);
    outside::closed(thread).map(Refusal::Closed).or_else(busy)
}

/// The threads a wish can be for, the last used first: the user's own that
/// something was said in, out of the way or not, and those archived lately,
/// for her to say that they are.
fn listed(model: &Model, now: Millis) -> Vec<Listed> {
    let mut all: Vec<_> = model
        .threads
        .values()
        .filter(|of| of.parent.is_none() && of.begun())
        .filter(|of| !of.archived || now - of.aside_at < LATELY)
        .collect();
    all.sort_by_key(|of| std::cmp::Reverse(of.changed_at));
    all.truncate(THREADS);
    let list = all.into_iter().map(|of| Listed {
        id: of.id,
        title: of.title.replace('"', ""),
        project: select::works_in(model, of.id).0.to_string(),
        status: of.status,
        is_here: of.is_listed(),
    });
    list.collect()
}

/// The thread, as she calls it: by its project where it is the only one
/// there, or by how its title begins.
pub(super) fn name(model: &Model, id: ThreadId) -> String {
    let project = select::works_in(model, id).0;
    let of_project = |of: &&Thread| of.begun() && select::works_in(model, of.id).0 == project;
    let mut others = select::listed(model).filter(of_project);
    let thread = model.threads.get(&id);
    if thread.is_some_and(Thread::is_listed) && !others.any(|of| of.id != id) {
        return project.to_string();
    }
    let title = thread.map(|of| of.title.clone());
    let title = brief::spoken(&title.unwrap_or_default());
    let mut words: Vec<&str> = title.split(' ').collect();
    if words.len() > WHOLE_TITLE {
        words.truncate(TITLE_BEGINS);
        while words.last().is_some_and(|word| wish::is_small(word)) {
            words.pop();
        }
    }
    let title = words.join(" ");
    let title = title.trim_end_matches(|of: char| !of.is_alphanumeric());
    format!("{title} in {project}")
}
