//! The computer's end: phones come in. One loop ([`Door`]) decides who may and
//! has a line to each that is there; tasks do what waits, and tell it what came
//! of it ([`Met`]).
//!
//! A phone is known by its key, which the connection proves. One that is not known
//! has to show the secret of the code that is shown just then, which is worth
//! nothing from then on. Everyone else is closed on, with a word that says so
//! ([`REFUSED`]), so that a phone can tell that from a computer that is away.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, Watcher};
use tokio::sync::mpsc::{Sender, UnboundedReceiver, UnboundedSender, channel};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep_until, timeout};

use super::computer::{Event, Order};
use super::frames::{self, Frame, MOST_FIRST, Own};
use super::line::{CLOSED, Gauge, Heard, Line, REFUSED, REPLACED};
use super::net::{self, Net};
use super::{MOST_FILE, MOST_STREAMS, answer};
use crate::remote::pairing::{self, Code, Computer, Key, Place, Secret};
use crate::remote::wire::{ToComputer, ToPhone, Want};

/// How long whoever connects has to prove their key, and how many may be at it;
/// and how long they have to say what they want, and how many may be at that
/// whom nobody knows, while a code is shown. Else those are closed on at once, or
/// they would keep the user's own phone out by saying nothing.
const PROVE_TIME: Duration = Duration::from_secs(3);
const MOST_AT_THE_DOOR: usize = 8;
const SHOW_TIME: Duration = Duration::from_secs(10);
const MOST_STRANGERS: usize = 8;
/// How long the relay is waited for before the user hears that it is not
/// reached, and before a code is shown without it.
const RELAY_TIME: Duration = Duration::from_secs(8);
/// How long an endpoint that could not be opened is left alone.
const OPENS_AGAIN: Duration = Duration::from_secs(30);
/// How long where the computer is found has to stay so before it is told: it
/// comes in pieces.
const SETTLES: Duration = Duration::from_millis(700);
/// How often it is looked how the lines are.
const LOOKS: Duration = Duration::from_secs(1);
/// How long a phone that was just paired may be missing among those the app
/// says are: it said so before it heard.
const FRESH: Duration = Duration::from_secs(10);
/// How long a file may take to get here.
const PUT_TIME: Duration = Duration::from_secs(20 * 60);
/// Where files of the phones go, in the app's data folder.
const FROM_PHONES: &str = "from-phones";

const NO_RELAY: &str =
    "The relay cannot be reached. Until it is, only phones in the same network can connect.";

/// Who is heard at the door.
#[derive(Default)]
struct Guests {
    phones: BTreeSet<Key>,
    /// A code is shown, so anyone may have it.
    strangers: bool,
}

enum Met {
    /// Someone wants the line, and has said this.
    Asks {
        connection: Connection,
        streams: (SendStream, RecvStream),
        secret: Option<Secret>,
        name: String,
    },
    Heard(u64, Heard<ToComputer>),
    Wants(u64, Want, SendStream),
    Put(u64, PathBuf),
}

/// The link's thread: waits until phones may come in, and has a runtime only
/// while they may.
pub(super) fn run(
    data: PathBuf,
    net: Net,
    mut orders: UnboundedReceiver<Order>,
    events: UnboundedSender<Event>,
) {
    let mut secret = None;
    let mut next = None;
    while let Some(order) = next.take().or_else(|| orders.blocking_recv()) {
        match order {
            Order::Open { phones, relay } => {
                let door = open(&data, net, phones, relay, &mut secret, &mut orders, &events);
                match super::in_a_runtime(door) {
                    Ok(order) => {
                        // A code is worth nothing once phones were turned off.
                        if order.is_none() {
                            secret = None;
                        }
                        next = order;
                    }
                    Err(why) => {
                        let _ = events.send(Event::Open(Err(why)));
                    }
                }
            }
            Order::Show(shown) => secret = shown,
            Order::Close | Order::Tell(..) | Order::Give(..) => {}
        }
    }
}

/// Lets phones in until they may not any more, or by another relay: then that
/// order is next.
async fn open(
    data: &Path,
    net: Net,
    phones: Vec<Key>,
    relay: String,
    secret: &mut Option<Secret>,
    orders: &mut UnboundedReceiver<Order>,
    events: &UnboundedSender<Event>,
) -> Option<Order> {
    let endpoint = loop {
        let opened = match net::key(data) {
            Ok(key) => net::computer(net, key, &relay).await,
            Err(why) => Err(why),
        };
        match opened {
            Ok(endpoint) => break endpoint,
            Err(why) => {
                let _ = events.send(Event::Open(Err(why)));
            }
        }
        let again = tokio::time::Instant::now() + OPENS_AGAIN;
        loop {
            tokio::select! {
                () = sleep_until(again) => break,
                order = orders.recv() => match order {
                    Some(Order::Show(shown)) => *secret = shown,
                    Some(open @ Order::Open { .. }) => return Some(open),
                    Some(Order::Close) | None => return None,
                    Some(Order::Tell(..) | Order::Give(..)) => {}
                }
            }
        }
    };
    let (met, mut meets) = channel(64);
    let (guests, seen) = watch::channel(Guests::default());
    let lets_in = tokio::spawn(lets_in(endpoint.clone(), seen, met.clone()));
    let has_relay = net == Net::World;
    let mut door = Door {
        data,
        place: net::place(&endpoint.addr()),
        endpoint,
        relay,
        phones: phones.into_iter().collect(),
        guests,
        fresh: BTreeMap::new(),
        secret,
        shown: None,
        lines: HashMap::new(),
        gauges: HashMap::new(),
        gives: HashMap::new(),
        last: 0,
        met,
        events,
        no_relay_since: has_relay.then(Instant::now),
        told_open: None,
        settles_at: None,
    };
    door.names_guests();
    if !has_relay {
        door.opened(Ok(()));
    }
    let next = door.goes_on(orders, &mut meets).await;
    lets_in.abort();
    door.shuts().await;
    next
}

struct Door<'a> {
    data: &'a Path,
    endpoint: Endpoint,
    relay: String,
    place: Place,
    phones: BTreeSet<Key>,
    /// The same for the task that takes in who connects.
    guests: watch::Sender<Guests>,
    /// Those that were paired and are not yet among those the app names.
    fresh: BTreeMap<Key, Instant>,
    /// Of the code that is shown, and the code as it was told.
    secret: &'a mut Option<Secret>,
    shown: Option<Code>,
    lines: HashMap<Key, Line<ToPhone>>,
    /// Also of those that are not there: what went over the line is counted from
    /// the app's start.
    gauges: HashMap<Key, Gauge>,
    /// What waits for [`Order::Give`], and on which line.
    gives: HashMap<u64, (u64, SendStream)>,
    /// The number given last, to a line or a wish.
    last: u64,
    met: Sender<Met>,
    events: &'a UnboundedSender<Event>,
    no_relay_since: Option<Instant>,
    told_open: Option<Result<(), String>>,
    /// When where the computer is found is looked at anew.
    settles_at: Option<Instant>,
}

impl Door<'_> {
    async fn goes_on(
        &mut self,
        orders: &mut UnboundedReceiver<Order>,
        meets: &mut tokio::sync::mpsc::Receiver<Met>,
    ) -> Option<Order> {
        let mut found = self.endpoint.watch_addr();
        let mut relays = self.endpoint.home_relay_status();
        let mut looks = tokio::time::interval(LOOKS);
        looks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let waits = self.told_open.is_none() || self.settles_at.is_some();
            let waits = waits || !self.lines.is_empty() || self.no_relay_since.is_some();
            tokio::select! {
                order = orders.recv() => match order {
                    None | Some(Order::Close) => return None,
                    Some(Order::Open { phones, relay }) if relay != self.relay => {
                        return Some(Order::Open { phones, relay });
                    }
                    Some(order) => self.does(order),
                },
                Some(met) = meets.recv() => self.meets(met),
                Ok(_) = found.updated() => self.settles_at = Some(Instant::now() + SETTLES),
                Ok(relays) = relays.updated() => {
                    if relays.iter().any(|relay| relay.is_connected()) {
                        self.no_relay_since = None;
                        self.settles_at = Some(Instant::now() + SETTLES);
                    } else if self.no_relay_since.is_none() {
                        self.no_relay_since = Some(Instant::now());
                    }
                }
                _ = looks.tick(), if waits => self.looks(),
            }
        }
    }

    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn does(&mut self, order: Order) {
        match order {
            Order::Open { phones, .. } => self.may_come(phones),
            Order::Show(secret) => {
                *self.secret = secret;
                self.shown = None;
                self.names_guests();
                self.shows();
            }
            Order::Tell(key, what) => {
                if let Some(line) = self.lines.get(&key) {
                    line.say(what);
                }
            }
            Order::Give(wish, what) => {
                // Who asked may be gone.
                if let Some((_, to)) = self.gives.remove(&wish) {
                    tokio::spawn(answer(to, what));
                }
            }
            Order::Close => unreachable!("the loop ends with it"),
        }
    }

    fn names_guests(&self) {
        self.guests.send_replace(Guests {
            phones: self.phones.clone(),
            strangers: self.secret.is_some(),
        });
    }

    fn may_come(&mut self, phones: Vec<Key>) {
        let now = Instant::now();
        self.phones = phones.into_iter().collect();
        self.fresh
            .retain(|key, since| !self.phones.contains(key) && now.duration_since(*since) < FRESH);
        self.phones.extend(self.fresh.keys());
        self.names_guests();
        let there = self.lines.keys().copied();
        let out: Vec<Key> = there.filter(|key| !self.phones.contains(key)).collect();
        for key in out {
            if let Some(line) = self.lines.remove(&key) {
                self.gone(line.number);
                line.ends(REFUSED);
                self.tell(Event::Left(key));
            }
        }
        // One that fails says so until this is told again.
        if let Some(told) = self.told_open.clone() {
            self.tell(Event::Open(told));
        }
    }

    fn opened(&mut self, came: Result<(), String>) {
        if self.told_open.as_ref() != Some(&came) {
            self.told_open = Some(came.clone());
            self.tell(Event::Open(came));
            self.shows();
        }
    }

    /// Tells the code, once it is known where the computer is found.
    fn shows(&mut self) {
        let (Some(secret), Some(_)) = (*self.secret, &self.told_open) else {
            return;
        };
        let code = Code {
            computer: Computer {
                key: Key(*self.endpoint.id().as_bytes()),
                name: super::this_computer(),
                place: self.place.clone(),
            },
            secret,
        };
        if self.shown.as_ref() != Some(&code) {
            self.shown = Some(code.clone());
            self.tell(Event::Shown(code));
        }
    }

    fn looks(&mut self) {
        let now = Instant::now();
        match self.no_relay_since {
            // Where it is found has the relay in it by then.
            None if self.settles_at.is_none() => self.opened(Ok(())),
            None => {}
            Some(since) if now - since >= RELAY_TIME => self.opened(Err(NO_RELAY.to_owned())),
            Some(_) => {}
        }
        if self.settles_at.is_some_and(|at| at <= now) {
            self.settles_at = None;
            let place = net::place(&self.endpoint.addr());
            if place != self.place {
                self.place = place;
                self.shows();
                for line in self.lines.values() {
                    line.say_own(Own::Found(self.place.clone()));
                }
            }
        }
        for (key, line) in &self.lines {
            let gauge = self.gauges.entry(*key).or_default();
            if let Some(way) = gauge.looks(&line.connection, now) {
                let _ = self.events.send(Event::Way(*key, way));
            }
        }
    }

    fn of(&self, number: u64) -> Option<Key> {
        let mut lines = self.lines.iter();
        let found = lines.find(|(_, line)| line.number == number);
        found.map(|(key, _)| *key)
    }

    /// What the line of this number asked for is wanted no more.
    fn gone(&mut self, number: u64) {
        self.gives.retain(|_, (line, _)| *line != number);
    }

    fn meets(&mut self, met: Met) {
        match met {
            Met::Asks {
                connection,
                streams,
                secret,
                name,
            } => self.lets(connection, streams, secret, &name),
            Met::Heard(number, heard) => {
                // One that has made way, or was put out, is not heard any more.
                let Some(key) = self.of(number) else {
                    return;
                };
                match heard {
                    Heard::Said(what) => self.tell(Event::Told(key, what)),
                    Heard::Own(Own::There) => self.lines[&key].say_own(Own::Here),
                    Heard::Own(_) => {}
                    Heard::Over => {
                        self.gone(number);
                        self.lines.remove(&key);
                        self.tell(Event::Left(key));
                    }
                }
            }
            Met::Wants(number, want, to) => {
                if let Some(key) = self.of(number) {
                    self.last += 1;
                    self.gives.insert(self.last, (number, to));
                    self.tell(Event::Wants(key, self.last, want));
                }
            }
            Met::Put(number, path) => {
                if let Some(key) = self.of(number) {
                    self.tell(Event::Put(key, path));
                }
            }
        }
    }

    /// Whether who connected is let in.
    fn lets(
        &mut self,
        connection: Connection,
        streams: (SendStream, RecvStream),
        shown: Option<Secret>,
        name: &str,
    ) {
        let key = Key(*connection.remote_id().as_bytes());
        let by_code = match (shown, &*self.secret) {
            (Some(shown), Some(secret)) => shown.is(secret),
            _ => false,
        };
        if !by_code && !self.phones.contains(&key) {
            connection.close(VarInt::from_u32(REFUSED), b"");
            return;
        }
        if by_code {
            *self.secret = None;
            self.shown = None;
            self.phones.insert(key);
            self.fresh.insert(key, Instant::now());
            self.names_guests();
            let name = pairing::called(name);
            let name = if name.is_empty() {
                "Phone".to_owned()
            } else {
                name
            };
            self.tell(Event::Paired(key, name));
        }
        if let Some(before) = self.lines.remove(&key) {
            self.gone(before.number);
            before.cut(REPLACED);
        }
        self.last += 1;
        let number = self.last;
        connection.set_max_concurrent_bi_streams(VarInt::from_u32(MOST_STREAMS));
        let takes = takes(
            connection.clone(),
            number,
            self.data.join(FROM_PHONES),
            self.met.clone(),
        );
        let mut line = Line::new(number, connection, streams, self.met.clone(), Met::Heard);
        line.also_hears(tokio::spawn(takes).abort_handle());
        line.say_own(Own::In(self.place.clone()));
        self.lines.insert(key, line);
        self.gauges.entry(key).or_default().begins();
        self.tell(Event::Came(key));
    }

    /// Says goodbye to everyone, and is gone.
    async fn shuts(&mut self) {
        let mut ends = Vec::new();
        for (key, line) in self.lines.drain() {
            ends.push(line.ends(CLOSED));
            let _ = self.events.send(Event::Left(key));
        }
        for end in ends {
            let _ = end.await;
        }
        let _ = timeout(super::CLOSE_TIME, self.endpoint.close()).await;
    }
}

/// Takes in whoever connects and may be heard, and hears what they say first.
async fn lets_in(endpoint: Endpoint, guests: watch::Receiver<Guests>, met: Sender<Met>) {
    let door = Arc::new(Semaphore::new(MOST_AT_THE_DOOR));
    let strangers = Arc::new(Semaphore::new(MOST_STRANGERS));
    while let Some(incoming) = endpoint.accept().await {
        let Ok(place) = Arc::clone(&door).try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let (guests, strangers) = (guests.clone(), Arc::clone(&strangers));
        let met = met.clone();
        tokio::spawn(async move {
            let Ok(accepting) = incoming.accept() else {
                return;
            };
            let Ok(Ok(connection)) = timeout(PROVE_TIME, accepting).await else {
                return;
            };
            drop(place);
            let key = Key(*connection.remote_id().as_bytes());
            let (known, open) = {
                let guests = guests.borrow();
                (guests.phones.contains(&key), guests.strangers)
            };
            let place = strangers.try_acquire().ok().filter(|_| open && !known);
            if !known && place.is_none() {
                connection.close(VarInt::from_u32(REFUSED), b"");
                return;
            }
            if let Ok(Some(asks)) = timeout(SHOW_TIME, asks(connection)).await {
                let _ = met.send(asks).await;
            }
        });
    }
}

async fn asks(connection: Connection) -> Option<Met> {
    let (send, mut recv) = connection.accept_bi().await.ok()?;
    let Ok(Frame::<()>::Own(Own::Line { secret, name })) =
        frames::read(&mut recv, MOST_FIRST).await
    else {
        connection.close(VarInt::from_u32(REFUSED), b"");
        return None;
    };
    Some(Met::Asks {
        connection,
        streams: (send, recv),
        secret: secret.and_then(|secret| super::from_digits(&secret)),
        name,
    })
}

/// Takes what a phone asks for and puts here beside its line.
async fn takes(connection: Connection, line: u64, into: PathBuf, met: Sender<Met>) {
    let mut taking = JoinSet::new();
    loop {
        tokio::select! {
            streams = connection.accept_bi() => {
                let Ok((send, recv)) = streams else { return };
                taking.spawn(take(send, recv, line, into.clone(), met.clone()));
            }
            Some(_) = taking.join_next() => {}
        }
    }
}

async fn take(
    mut send: SendStream,
    mut recv: RecvStream,
    line: u64,
    into: PathBuf,
    met: Sender<Met>,
) {
    match timeout(SHOW_TIME, frames::read::<()>(&mut recv, MOST_FIRST)).await {
        Ok(Ok(Frame::Own(Own::Want(want)))) => {
            let _ = met.send(Met::Wants(line, want, send)).await;
        }
        Ok(Ok(Frame::Own(Own::Put { name, length }))) => {
            let came = match timeout(PUT_TIME, recv.read_to_end(MOST_FILE)).await {
                Ok(Ok(bytes)) if bytes.len() as u64 == length => {
                    let keeps = tokio::task::spawn_blocking(move || keep(&into, &name, &bytes));
                    let kept = keeps
                        .await
                        .unwrap_or_else(|error| Err(std::io::Error::other(error)));
                    kept.map_err(|error| format!("The computer could not keep the file: {error}."))
                }
                _ => Err("The file did not arrive whole.".to_owned()),
            };
            if let Ok(path) = &came {
                let _ = met.send(Met::Put(line, path.clone())).await;
            }
            let path = came.map(|path| path.to_string_lossy().into_owned().into_bytes());
            answer(send, path).await;
        }
        _ => {
            let _ = send.reset(VarInt::from_u32(0));
        }
    }
}

/// Writes a file of a phone's, under a name of this computer's own.
fn keep(into: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(into)?;
    let mut random = [0; 6];
    let failed = |error: getrandom::Error| std::io::Error::other(error.to_string());
    getrandom::fill(&mut random).map_err(failed)?;
    let prefix = super::digits(&random);
    let half = into.join(format!("{prefix}.part"));
    let path = into.join(format!("{prefix}-{}", cleaned(name)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&half)
        .and_then(|mut file| std::io::Write::write_all(&mut file, bytes))
        .and_then(|()| fs::rename(&half, &path));
    if written.is_err() {
        let _ = fs::remove_file(&half);
    }
    written.map(|()| path)
}

/// The end of a file's name with nothing in it that means something in a path or
/// a shell.
fn cleaned(name: &str) -> String {
    const MOST: usize = 60;
    let letters = name.chars().map(|letter| match letter {
        '.' | '-' | '_' => letter,
        letter if letter.is_alphanumeric() => letter,
        _ => '_',
    });
    let letters: Vec<char> = letters.collect();
    let end = &letters[letters.len().saturating_sub(MOST)..];
    let name: String = end.iter().collect();
    let name = name.trim_start_matches(['.', '-']);
    if name.is_empty() { "file" } else { name }.to_owned()
}
