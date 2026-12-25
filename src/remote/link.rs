//! What carries what a phone and the computer tell each other: iroh. Each is an
//! endpoint, found by its key and reached straight through the routers between
//! the two where that works, through a relay where it does not. Either way only
//! the two read what is sent.
//!
//! It runs on a thread of its own and knows nothing of what it carries but its
//! types. It is told [`computer::Order`]s or [`phone::Order`]s, and tells
//! [`computer::Event`]s or [`phone::Event`]s; both are channels, so the tests can
//! be the other end themselves.

use std::path::PathBuf;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// How the two are in touch, for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Way {
    /// Nothing is between the two but the network; else a relay passes it on.
    pub(crate) direct: bool,
    /// How long something is on its way there and back, in milliseconds.
    pub(crate) takes: u32,
    /// The bytes that were sent and that came since the app started, with all
    /// that keeps the line.
    pub(crate) sent: u64,
    pub(crate) came: u64,
}

/// The two ends of what runs it. It ends as the orders do.
pub(crate) struct Line<Order, Event> {
    pub(crate) orders: UnboundedSender<Order>,
    pub(crate) events: UnboundedReceiver<Event>,
}

/// What runs a line, on the computer or on a phone; the tests have a stand-in.
/// Nothing is on the network before the first order says so. The key of this
/// device is kept in the folder `data`, and made there the first time.
pub(crate) trait Carrier: Send + Sync {
    fn computer(&self, data: PathBuf) -> Line<computer::Order, computer::Event>;
    fn phone(&self, data: PathBuf) -> Line<phone::Order, phone::Event>;
}

/// On the computer: phones come in.
pub(crate) mod computer {
    use super::super::pairing::{Code, Key, Secret};
    use super::super::wire::{ToComputer, ToPhone, Want};
    use super::{PathBuf, Way};

    #[derive(Debug)]
    pub(crate) enum Order {
        /// Phones may come in: these, by their keys, and who shows the secret
        /// of a code. Told again as they change; one that is not among them any
        /// more is put out. `relay` is the user's own, empty for the public ones.
        Open {
            phones: Vec<Key>,
            relay: String,
        },
        /// None may any more, and nothing is on the network.
        Close,
        /// A code with this secret is shown: it is told as [`Event::Shown`]. It
        /// holds until another is, until none is, or until a phone came in by it.
        Show(Option<Secret>),
        Tell(Key, ToPhone),
        /// The answer to [`Event::Wants`] of this number.
        Give(u64, Result<Vec<u8>, String>),
    }

    #[derive(Debug)]
    pub(crate) enum Event {
        /// Phones can come in from now on; or not, and why, until this is told
        /// again.
        Open(Result<(), String>),
        /// The code for the last [`Order::Show`], and again as where the computer
        /// is found changes.
        Shown(Code),
        /// One that had the secret of the code came in, and is called so.
        Paired(Key, String),
        /// One of the phones is there from now on. It says hello next.
        Came(Key),
        Way(Key, Way),
        Left(Key),
        Told(Key, ToComputer),
        /// A phone asks for something, to be answered under this number.
        Wants(Key, u64, Want),
        /// A phone put a file here, which it was told then. It is the app's to
        /// delete.
        Put(Key, PathBuf),
    }
}

/// On a phone: it looks for its computer for as long as it is to.
pub(crate) mod phone {
    use super::super::pairing::{Code, Computer, Place};
    use super::super::wire::{ToComputer, ToPhone, Want};
    use super::{PathBuf, Way};

    #[derive(Debug)]
    pub(crate) enum Order {
        /// It is to come in at the computer by its code, and is called so.
        /// Then as [`Order::Reach`].
        Pair(Code, String),
        /// It is to be in touch with the computer, and looks for it again
        /// whenever it is not. `eager`, it does so at once and often: the user is
        /// looking. Told again as that changes, and as the network did: it is
        /// looked at once then whether the other is still there.
        Reach {
            computer: Computer,
            eager: bool,
        },
        /// It is not to be any more, until told again. Nothing is on the network.
        Rest,
        Tell(ToComputer),
        /// Asks for something, under a number of the phone's own.
        Ask(u64, Want),
        /// Puts a file on the computer, under such a number.
        Put(u64, PathBuf),
    }

    #[derive(Debug)]
    pub(crate) enum Event {
        /// It is paired; the computer is called and found so.
        Paired(Computer),
        /// It is not, and why: the code is old, the computer is not there.
        NotPaired(String),
        /// It is there from now on.
        Came,
        Way(Way),
        /// Where it is found is known better: to be kept.
        Found(Place),
        /// It is not there any more, or still not, and why in a few words. It is
        /// looked for again by itself.
        Left(String),
        /// The computer lets this phone in no more.
        Refused,
        Told(ToPhone),
        /// What was asked for or put: the bytes, or the path there.
        Given(u64, Result<Vec<u8>, String>),
        IsPut(u64, Result<String, String>),
    }
}

/// A stand-in until the real one is merged.
pub(crate) struct Iroh;

impl Carrier for Iroh {
    fn computer(&self, _: PathBuf) -> Line<computer::Order, computer::Event> {
        unimplemented!()
    }
    fn phone(&self, _: PathBuf) -> Line<phone::Order, phone::Event> {
        unimplemented!()
    }
}
