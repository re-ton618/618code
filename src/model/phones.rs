//! The user's phones, on the computer: which may drive this app
//! ([`crate::remote`]), which are there, and the code that pairs one more. What
//! they are told and what they have done is in the modules under this.
//!
//! Nothing is on the network until the user has a code shown or a phone is
//! paired, nor while they turned it off.

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;

use super::{Millis, Model, Outcome, Reach};
use crate::format;
use crate::remote::link::Way;
use crate::remote::pairing::{Key, Phone};

/// How long a code holds.
pub(crate) const CODE_HOLDS: Millis = 10 * 60_000;

#[derive(Debug, Default)]
pub(crate) struct State {
    /// Those that are paired, in the order they were. Kept.
    pub(crate) paired: Vec<Phone>,
    /// Those of them that are there.
    pub(crate) there: BTreeMap<Key, There>,
    pub(crate) code: Shown,
    /// Why no phone can come in, though the user wants it.
    pub(crate) trouble: Option<SharedString>,
}

/// A phone that is there.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct There {
    pub(crate) way: Way,
    /// The user looks at the app on it.
    pub(crate) in_front: bool,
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
    /// The phone is not to come in any more.
    Removed(Key),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let of = &mut model.phones;
    match message {
        Message::CodeWanted(true) if of.code == Shown::None => of.code = Shown::Waiting,
        Message::CodeWanted(true) => {}
        Message::CodeWanted(false) => of.code = Shown::None,
        Message::Removed(key) => {
            of.paired.retain(|phone| phone.key != key);
            of.there.remove(&key);
        }
    }
    Reach::Model.into()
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
    let by = if way.direct {
        "Direct"
    } else {
        "Through a relay"
    };
    match way.takes {
        // It just came, and nothing went there and back yet.
        0 => "Connected".into(),
        takes => format!("{by}, {takes} ms").into(),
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
