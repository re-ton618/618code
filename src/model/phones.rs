//! The user's phones, on the computer: which may drive this app
//! ([`crate::remote`]), which are there, and the code that pairs one more. What
//! they are told and what they have done is in the modules under this.
//!
//! Nothing is on the network until the user has a code shown or a phone is
//! paired, nor while they turned it off.

mod acts;
pub(crate) mod tells;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, VecDeque};

use nsh_core::prelude::SharedString;

use super::{Effect, Millis, Model, Outcome, Reach, ThreadId, news};
use crate::format;
use crate::remote::link::Way;
use crate::remote::pairing::{Key, Phone};
use crate::remote::wire::{self, Act};

/// How long a code holds.
pub(crate) const CODE_HOLDS: Millis = 10 * 60_000;
/// How many of the last acts of a phone are known, by what came of them: one
/// that is told again is not done again.
const MOST_DONE: usize = 500;

/// What came of an act: the number of the thread it began, if it began one, or
/// why it was not done, for the user.
pub(crate) type Came = Result<Option<u32>, String>;

#[derive(Debug, Default)]
pub(crate) struct State {
    /// Those that are paired, in the order they were. Kept.
    pub(crate) paired: Vec<Phone>,
    /// Those of them that are there.
    pub(crate) there: BTreeMap<Key, There>,
    pub(crate) code: Shown,
    /// Why no phone can come in, though the user wants it.
    pub(crate) trouble: Option<SharedString>,
    pub(crate) own: Own,
}

/// What only this module goes by.
#[derive(Debug, Default)]
pub(crate) struct Own {
    /// The user looks at where a code shows.
    looked_for: bool,
    /// The `618code` command told one, which holds until then whoever looks.
    told_until: Option<Millis>,
    /// How many codes there were, and until when the last one that was made holds.
    codes: u64,
    holds_until: Millis,
    done: BTreeMap<Key, VecDeque<(u64, Came)>>,
    /// The last news of each thread for the phones that are not there.
    untold: BTreeMap<Key, BTreeMap<ThreadId, Option<wire::Notice>>>,
}

/// A phone that is there.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct There {
    pub(crate) way: Way,
    /// The user looks at the app on it.
    pub(crate) in_front: bool,
    /// The thread whose page shows there.
    pub(crate) at: Option<ThreadId>,
}

/// The code a phone scans.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Shown {
    /// Nobody asked for one.
    #[default]
    None,
    /// It is made: the way out of this network is looked for first.
    Waiting,
    /// It is this, as text, and holds until then.
    Code { text: SharedString, until: Millis },
    /// This phone came in by it.
    Taken(SharedString),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The user looks at where a code shows, and wants one; or does not any
    /// more, and it is worth nothing from then on.
    CodeWanted(bool),
    /// The user has the `618code` command tell one, which holds though nobody
    /// looks at it in the app.
    CodeAsked,
    /// The one there is holds no more.
    CodeOver,
    /// The phone is not to come in any more.
    Removed(Key),
    /// What follows is of the line. This is the text of the code.
    CodeShown(SharedString),
    /// Phones can come in, or why not.
    Opened(Result<(), SharedString>),
    /// This phone came in by the code. Times are the system's.
    Paired(Phone),
    Came(Key, Millis),
    /// It is called so by now.
    Named(Key, String),
    Way(Key, Way),
    Left(Key, Millis),
    /// The user has this thread before them on it, if one, and looks at it.
    Looks {
        phone: Key,
        at: Option<ThreadId>,
        in_front: bool,
    },
    /// The user did something on it, under a number of its own.
    Did {
        phone: Key,
        number: u64,
        /// They saw this run of the app as they did.
        of_this_run: bool,
        act: Act,
    },
}

/// What the store is to have told.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Order {
    /// What came of the act of this number, after all that it changed.
    Answer {
        phone: Key,
        number: u64,
        came: Came,
    },
    News(Key, wire::News),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let of = &mut model.phones;
    match message {
        Message::CodeWanted(true) => {
            of.own.looked_for = true;
            // That a phone came in is told first.
            if of.code == Shown::None {
                of.make_code(now);
            }
        }
        Message::CodeWanted(false) => {
            of.own.looked_for = false;
            if of.own.told_until.is_none() || !of.has_code() {
                of.no_code(Shown::None);
            }
        }
        Message::CodeAsked => {
            of.make_code(now);
            of.own.told_until = Some(of.own.holds_until);
        }
        Message::CodeOver => {
            of.own.told_until = None;
            match of.own.looked_for {
                true => of.make_code(now),
                false => of.no_code(Shown::None),
            }
        }
        Message::CodeShown(text) => {
            if of.has_code() {
                let until = of.own.holds_until;
                of.code = Shown::Code { text, until };
            }
        }
        Message::Opened(is_open) => of.trouble = is_open.err(),
        Message::Removed(key) => {
            of.paired.retain(|phone| phone.key != key);
            of.there.remove(&key);
            // What it did stays known: it tells what was not answered once more if
            // it is ever paired again.
            of.own.untold.remove(&key);
            return vec![Effect::SavePhones].into();
        }
        Message::Paired(phone) => {
            of.no_code(Shown::Taken(phone.name.clone().into()));
            match of.paired.iter_mut().find(|known| known.key == phone.key) {
                Some(known) => *known = phone,
                None => of.paired.push(phone),
            }
            return vec![Effect::SavePhones].into();
        }
        Message::Came(key, clock) => {
            let Some(phone) = of.phone(key) else {
                return Reach::Nothing.into();
            };
            phone.last_seen = clock;
            of.there.insert(key, There::default());
            let untold = of.own.untold.remove(&key).unwrap_or_default();
            let news = untold.into_iter().map(|(thread, notice)| {
                let thread = thread.0;
                Effect::Phones(Order::News(key, wire::News { thread, notice }))
            });
            return news.chain([Effect::SavePhones]).collect::<Vec<_>>().into();
        }
        Message::Named(key, name) => {
            let phone = of.phone(key).filter(|phone| phone.name != name);
            let Some(phone) = phone.filter(|_| !name.trim().is_empty()) else {
                return Reach::Nothing.into();
            };
            phone.name = name;
            return vec![Effect::SavePhones].into();
        }
        Message::Way(key, way) => match of.there.get_mut(&key) {
            Some(there) if there.way != way => there.way = way,
            _ => return Reach::Nothing.into(),
        },
        Message::Left(key, clock) => {
            if of.there.remove(&key).is_none() {
                return Reach::Nothing.into();
            }
            if let Some(phone) = of.phone(key) {
                phone.last_seen = clock;
            }
            return vec![Effect::SavePhones].into();
        }
        Message::Looks {
            phone,
            at,
            in_front,
        } => {
            let is_new = |there: &&mut There| (there.at, there.in_front) != (at, in_front);
            let Some(there) = of.there.get_mut(&phone).filter(is_new) else {
                return Reach::Nothing.into();
            };
            (there.at, there.in_front) = (at, in_front);
        }
        Message::Did {
            phone,
            number,
            of_this_run,
            act,
        } => {
            if of.phone(phone).is_none() {
                return Reach::Nothing.into();
            }
            let before = of.own.done.get(&phone).and_then(|done| {
                let is = |(of, _): &&(u64, Came)| *of == number;
                done.iter().rev().find(is).map(|(_, came)| came.clone())
            });
            let (came, mut effects) = match before {
                Some(came) => (came, Vec::new()),
                None => {
                    let done = acts::act(model, now, act, of_this_run);
                    let (came, effects) = match done {
                        Ok((began, effects)) => (Ok(began), effects),
                        Err(why) => (Err(why), Vec::new()),
                    };
                    let done = model.phones.own.done.entry(phone).or_default();
                    if done.len() == MOST_DONE {
                        done.pop_front();
                    }
                    done.push_back((number, came.clone()));
                    (came, effects)
                }
            };
            effects.push(Effect::Phones(Order::Answer {
                phone,
                number,
                came,
            }));
            return effects.into();
        }
    }
    Reach::Model.into()
}

impl State {
    fn phone(&mut self, key: Key) -> Option<&mut Phone> {
        self.paired.iter_mut().find(|phone| phone.key == key)
    }

    /// Whether one is there or made.
    fn has_code(&self) -> bool {
        matches!(self.code, Shown::Waiting | Shown::Code { .. })
    }

    fn make_code(&mut self, now: Millis) {
        self.code = Shown::Waiting;
        self.own.codes += 1;
        self.own.holds_until = now + CODE_HOLDS;
    }

    fn no_code(&mut self, shown: Shown) {
        self.code = shown;
        self.own.told_until = None;
    }

    /// Phones may come in from now on, or not: none is there then, and a code
    /// is another one afterwards.
    pub(super) fn turned(&mut self, now: Millis) {
        self.there.clear();
        self.trouble = None;
        self.own.told_until = None;
        if self.has_code() {
            match self.own.looked_for {
                true => self.make_code(now),
                false => self.no_code(Shown::None),
            }
        }
    }
}

/// The phones are told what is new in the thread, or that it is over: all of
/// them but those that have it before the user. One that is not there is told as
/// it comes.
pub(super) fn tell(
    model: &mut Model,
    thread: ThreadId,
    notice: Option<(news::Kind, news::Notice)>,
) -> Vec<Effect> {
    if !model.settings.phones.on {
        return Vec::new();
    }
    let notice = notice.map(|(kind, of)| wire::Notice {
        kind: match kind {
            news::Kind::Finished => wire::NewsKind::Finished,
            news::Kind::Failed => wire::NewsKind::Failed,
            news::Kind::NeedsYou => wire::NewsKind::NeedsYou,
        },
        title: of.title,
        says: of.says,
    });
    let of = &mut model.phones;
    let mut effects = Vec::new();
    for Phone { key, .. } in &of.paired {
        let notice = notice.clone();
        match of.there.get(key) {
            Some(there) if notice.is_some() && there.looks_at(thread) => {}
            Some(_) => {
                let thread = thread.0;
                let news = wire::News { thread, notice };
                effects.push(Effect::Phones(Order::News(*key, news)));
            }
            None => {
                of.own
                    .untold
                    .entry(*key)
                    .or_default()
                    .insert(thread, notice);
            }
        }
    }
    effects
}

impl There {
    fn looks_at(&self, thread: ThreadId) -> bool {
        self.in_front && self.at == Some(thread)
    }
}

// Selects.

/// What the bar's cell tells: whether any phone is there, and which.
pub(crate) fn overview(model: &Model) -> (bool, SharedString) {
    let State { paired, there, .. } = &model.phones;
    let is_there = |phone: &&Phone| there.contains_key(&phone.key);
    let names = paired.iter().filter(is_there);
    let names: Vec<_> = names.map(|phone| phone.name.as_str()).collect();
    let says = match names[..] {
        [] if paired.is_empty() => "Pair a phone".into(),
        [] => "No phone is connected".into(),
        [name] => format!("{name} is connected").into(),
        _ => format!("{} are connected", names.join(" and ")).into(),
    };
    (!names.is_empty(), says)
}

pub(crate) fn paired(model: &Model, key: Key) -> Option<&Phone> {
    model.phones.paired.iter().find(|phone| phone.key == key)
}

/// How a phone is: in touch and by which way, or when it last was. `now` is
/// the system's clock, as what is kept of the phone is.
pub(crate) fn how(model: &Model, phone: &Phone, now: Millis) -> SharedString {
    let Some(There { way, .. }) = model.phones.there.get(&phone.key) else {
        // It was there as it was paired.
        let ago = format::ago(now - phone.last_seen.max(phone.since));
        return match &*ago {
            "now" => "Last seen just now".into(),
            ago => format!("Last seen {ago} ago").into(),
        };
    };
    match way.takes {
        // It just came, and nothing went there and back yet.
        0 => "Connected".into(),
        takes => format!("{}, {takes} ms", by(*way)).into(),
    }
}

pub(crate) const fn by(way: Way) -> &'static str {
    if way.direct {
        "Direct"
    } else {
        "Through a relay"
    }
}

/// The address of a relay as it was typed, empty for the public ones; none
/// where it cannot be one.
pub(crate) fn relay(typed: &str) -> Option<SharedString> {
    let typed = typed.trim();
    let mut schemes = ["https://", "http://"].iter();
    let host = schemes.find_map(|scheme| typed.strip_prefix(scheme));
    let whole = host.is_some_and(|host| {
        !host.is_empty() && !host.starts_with('/') && !host.contains(char::is_whitespace)
    });
    (whole || typed.is_empty()).then(|| typed.to_owned().into())
}

/// Whether phones are told of news.
pub(super) fn hear_news(model: &Model) -> bool {
    model.settings.phones.on && !model.phones.paired.is_empty()
}

/// The threads the user has before them on a phone.
pub(super) fn looked_at(model: &Model) -> impl Iterator<Item = ThreadId> {
    let in_front = model.phones.there.values().filter(|there| there.in_front);
    in_front.filter_map(|there| there.at)
}

/// Whether the code holds no more by `now`.
pub(crate) fn code_is_over(model: &Model, now: Millis) -> bool {
    let of = &model.phones;
    match of.code {
        Shown::Code { until, .. } => until <= now,
        Shown::Waiting => of.own.holds_until <= now,
        Shown::None | Shown::Taken(_) => false,
    }
}

/// Who may come in, as the line is told.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MayCome {
    /// Anybody at all.
    pub(crate) any: bool,
    pub(crate) paired: Vec<Key>,
    /// Which code is to be there: another number is another one.
    pub(crate) code: Option<u64>,
    pub(crate) relay: SharedString,
}

pub(crate) fn may_come(model: &Model) -> MayCome {
    let of = &model.phones;
    let settings = &model.settings.phones;
    let has_code = of.has_code();
    MayCome {
        any: settings.on && (has_code || !of.paired.is_empty()),
        paired: of.paired.iter().map(|phone| phone.key).collect(),
        code: has_code.then_some(of.own.codes),
        relay: settings.relay.clone(),
    }
}
