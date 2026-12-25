//! What carries what a phone and the computer tell each other: iroh. Each is an
//! endpoint, found by its key and reached straight through the routers between
//! the two where that works, through a relay where it does not. Either way only
//! the two read what is sent.
//!
//! It runs on a thread of its own and knows nothing of what it carries but its
//! types. It is told [`computer::Order`]s or [`phone::Order`]s, and tells
//! [`computer::Event`]s or [`phone::Event`]s; both are channels, so the tests can
//! be the other end themselves.
//!
//! [`door`] is the computer's end, where phones come in, and [`seek`] a phone's,
//! which looks for its computer. What a connection carries is in [`frames`] and
//! [`line`](self::line), what either is on the network with in [`net`].

mod door;
mod frames;
mod line;
mod net;
mod seek;
#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::endpoint::SendStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::pairing::{self, Secret};
use net::Net;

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

/// The most bytes of what is asked for or put, and how many of them are on their
/// way at once: the rest waits.
const MOST_FILE: usize = 40 * 1024 * 1024;
const AT_ONCE: usize = 3;
/// The streams a phone may have open: the line, and those, of which one may
/// still end as the next begins.
const MOST_STREAMS: u32 = 1 + 2 * AT_ONCE as u32;
/// How long the network has to be left properly.
const CLOSE_TIME: Duration = Duration::from_millis(1_500);
/// How an answer beside the line begins: it is what was asked for, or why not.
const GIVEN: u8 = 0;
const NOT_GIVEN: u8 = 1;

/// Answers on a stream beside the line.
async fn answer(mut to: SendStream, what: Result<Vec<u8>, String>) {
    let what = what.and_then(|bytes| {
        let fits = bytes.len() <= MOST_FILE;
        fits.then_some(bytes)
            .ok_or_else(|| "It is too large for the phone.".to_owned())
    });
    let (first, bytes) = match what {
        Ok(bytes) => (GIVEN, bytes),
        Err(why) => (NOT_GIVEN, why.into_bytes()),
    };
    // Who asked may be gone.
    if to.write_all(&[first]).await.is_ok() && to.write_all(&bytes).await.is_ok() {
        let _ = to.finish();
    }
}

/// Puts a file at this place that is the user's alone, by way of one at `half`:
/// it is there whole or not at all.
fn put_private(bytes: &[u8], half: &Path, at: &Path) -> io::Result<()> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let put = options
        .open(half)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(half, at));
    if put.is_err() {
        let _ = fs::remove_file(half);
    }
    put
}

fn from_digits(text: &str) -> Option<Secret> {
    let number = u128::from_str_radix(text, 16).ok()?;
    (text.len() == 32).then_some(Secret(number.to_be_bytes()))
}

/// The real one.
pub(crate) struct Iroh;

impl Carrier for Iroh {
    fn computer(&self, data: PathBuf) -> Line<computer::Order, computer::Event> {
        on_a_thread(move |orders, events| door::run(data, Net::World, orders, events))
    }

    fn phone(&self, data: PathBuf) -> Line<phone::Order, phone::Event> {
        on_a_thread(move |orders, events| seek::run(data, Net::World, orders, events))
    }
}

/// Has `run` go on for as long as there is who gives it orders.
fn on_a_thread<Order: Send + 'static, Event: Send + 'static>(
    run: impl FnOnce(UnboundedReceiver<Order>, UnboundedSender<Event>) + Send + 'static,
) -> Line<Order, Event> {
    let (orders, to_do) = unbounded_channel();
    let (tells, events) = unbounded_channel();
    let thread = std::thread::Builder::new().name("link".to_owned());
    if let Err(error) = thread.spawn(move || run(to_do, tells)) {
        log::error!("the link to the phone did not start: {error}");
    }
    Line { orders, events }
}

/// Runs `session` in a runtime of its own, which is gone after it.
fn in_a_runtime<T>(session: impl Future<Output = T>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("link")
        .enable_all()
        .build()
        .map_err(|error| format!("The link could not start: {error}."))?;
    let came = runtime.block_on(session);
    runtime.shutdown_timeout(Duration::from_millis(500));
    Ok(came)
}

/// What this computer is called, for the user of a phone.
pub(crate) fn this_computer() -> String {
    let system = || std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
    let asked = || {
        let said = std::process::Command::new("hostname").output().ok()?;
        String::from_utf8(said.stdout).ok()
    };
    let name = std::env::var("COMPUTERNAME").ok().or_else(system);
    let name = name.or_else(asked).unwrap_or_default();
    // Without the network's name behind it.
    let name = pairing::called(name.split('.').next().unwrap_or_default());
    if name.is_empty() {
        "Computer".to_owned()
    } else {
        name
    }
}

/// On the computer: phones come in.
pub(crate) mod computer {
    use super::super::pairing::{Code, Key, Secret};
    use super::super::wire::{ToComputer, ToPhone, Want};
    use super::Way;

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
