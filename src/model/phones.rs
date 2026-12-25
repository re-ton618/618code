//! The user's phones, on the computer: which may drive this app
//! ([`crate::remote`]), which are there, and the code that pairs one more. What
//! they are told and what they have done is in the modules under this.
//!
//! Nothing is on the network until the user has a code shown or a phone is
//! paired, nor while they turned it off.

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;

use super::Millis;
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

// Selects.

/// How the bar's cell stands: whether any phone is paired, and is there.
pub(crate) fn overview(model: &super::Model) -> (bool, bool) {
    let of = &model.phones;
    (!of.paired.is_empty(), !of.there.is_empty())
}
