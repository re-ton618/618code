//! The user's computer, on a phone: which it is, whether it is there, and what
//! the user wants done that it did not answer yet ([`crate::remote`]). The rest of
//! the model is a copy of the computer's here: how it is taken in and what goes
//! back is in the modules under this.

use nsh_core::prelude::SharedString;

use super::Millis;
use crate::remote::link::Way;
use crate::remote::pairing::Computer;

/// The threads that are only on this phone have numbers from here on: one that
/// begins has the computer's once its first message is there.
pub(crate) const OWN_THREADS: u32 = 1 << 31;

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The one this phone is paired with. Kept.
    pub(crate) paired: Option<Computer>,
    pub(crate) line: Line,
    /// The version of its app, empty until it told.
    pub(crate) version: SharedString,
    /// It is being paired, or why the last try came to nothing.
    pub(crate) pairing: Pairing,
}

/// Whether the computer is there.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Line {
    /// It is looked for.
    #[default]
    Looking,
    There(Way),
    /// It was not found, or went, then and why; it is looked for again.
    Away {
        since: Millis,
        why: SharedString,
    },
    /// It lets this phone in no more.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Pairing {
    #[default]
    None,
    Trying,
    Failed(SharedString),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// A code was scanned, pasted or opened as a link.
    CodeGiven(String),
    /// The phone is to know the computer no more.
    Forgotten,
}
