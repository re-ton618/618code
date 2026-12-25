//! A phone's end: it looks for its computer for as long as it is to. One loop
//! ([`Seek`]) decides; tasks do what waits, and tell it what came of it ([`Met`]).
//!
//! # When the computer is not there
//!
//! While the user looks (`eager`) both ends show a sign of life at least every 5
//! seconds, so silence for [`SILENCE`] says that the line is gone, long before the
//! connection itself gives up. Then, and as the network changed and the line does
//! not answer, it is cut and another is begun: iroh would send the first words of
//! a second one only by the way that was good for the first. The next one has an
//! endpoint of its own ([`Seek::anew`]): the old one waits up to 16 seconds until
//! it tries the relay again.
//!
//! A phone that came into another network does not wait for an answer: Android
//! lets no app see by which network it goes out, and without that iroh waits 5
//! seconds until it takes up what it is in now.
//!
//! Once the user does not look, what is tried costs battery, so it is tried
//! seldom, and nothing is sent to find out whether the computer is there.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{Receiver, Sender, UnboundedReceiver, UnboundedSender, channel};
use tokio::task::AbortHandle;
use tokio::time::{sleep_until, timeout};

use super::frames::{self, Frame, MOST_FIRST, Own};
use super::line::{CLOSED, Gauge, Heard, Line, REFUSED, REPLACED, why_closed};
use super::net::{self, ALPN, Net};
use super::phone::{Event, Order};
use super::{AT_ONCE, GIVEN, MOST_FILE};
use crate::format::in_digits;
use crate::remote::pairing::{Code, Computer, Place, Secret};
use crate::remote::wire::{ToComputer, ToPhone};

/// How long nothing may come before the line is taken for gone, and how long the
/// computer has to answer when it is asked.
const SILENCE: Duration = Duration::from_secs(9);
const ANSWER_TIME: Duration = Duration::from_secs(3);
/// How long one try may take, while the user looks and else.
const TRY_TIME: Duration = Duration::from_secs(10);
const TRY_TIME_ASIDE: Duration = Duration::from_secs(20);
/// How long it is until the next one: the last holds from then on.
const AGAIN: [u64; 6] = [0, 1, 2, 4, 8, 10];
const AGAIN_ASIDE: [u64; 4] = [15, 30, 60, 120];
/// After how many that failed the next begins with an endpoint of its own: what
/// iroh made of the network may be what is wrong.
const ANEW: usize = 4;
/// How long a direct way is looked for in a network it came into.
const LOOKS_AROUND: Duration = Duration::from_secs(15);
/// How long a phone that has a code tries to come in.
const PAIR_TIME: Duration = Duration::from_secs(30);
/// How long the way of a connection that was cut takes to be forgotten.
const FORGETS: Duration = Duration::from_millis(30);
/// How often it is looked how the line is.
const LOOKS: Duration = Duration::from_secs(1);
const LOOKS_ASIDE: Duration = Duration::from_secs(5);
/// How long something that was asked for may go without a byte.
const GIVE_TIME: Duration = Duration::from_secs(45);

const AWAY: &str = "The computer cannot be reached. It may be off, asleep or offline.";
const WENT: &str = "618code was closed on the computer, or phones are turned off there.";
const MOVED: &str = "The phone is in another network now.";
const LOST: &str = "The connection was lost.";
const OLD_CODE: &str = "This code is not good any more. Show a new one on the computer.";
const NOT_THERE: &str = "The computer is not connected.";

enum Met {
    Tried(u64, Result<Tried, Refusal>),
    Heard(u64, Heard<ToPhone>),
}

struct Tried {
    connection: Connection,
    streams: (SendStream, RecvStream),
    place: Place,
}

enum Refusal {
    /// The computer lets this phone in no more.
    Refused,
    Failed(String),
}

/// What is looked for.
struct Goal {
    computer: Computer,
    eager: bool,
    /// The secret it is to be let in by, what the phone is called, and until when
    /// that is tried.
    pairs: Option<(Secret, String, Instant)>,
}

impl Goal {
    fn pairs(code: Code, name: String) -> Self {
        Self {
            computer: code.computer,
            eager: true,
            pairs: Some((code.secret, name, Instant::now() + PAIR_TIME)),
        }
    }
}

/// The link's thread: waits until a computer is looked for, and has a runtime only
/// while one is.
pub(super) fn run(
    data: PathBuf,
    net: Net,
    mut orders: UnboundedReceiver<Order>,
    events: UnboundedSender<Event>,
) {
    while let Some(order) = orders.blocking_recv() {
        let goal = match order {
            Order::Pair(code, name) => Goal::pairs(code, name),
            Order::Reach { computer, eager } => Goal {
                computer,
                eager,
                pairs: None,
            },
            Order::Rest | Order::Tell(_) => continue,
            asked @ (Order::Ask(..) | Order::Put(..)) => {
                not_there(asked, &events);
                continue;
            }
        };
        let is_paired = goal.pairs.is_none();
        let came = super::in_a_runtime(async {
            let (met, meets) = channel(64);
            let mut seek = Seek {
                data: &data,
                net,
                goal,
                endpoint: None,
                quiet_at: None,
                line: None,
                tries: None,
                failed: 0,
                anew: false,
                again: Some(Instant::now()),
                asked: None,
                told: None,
                gauge: Gauge::default(),
                last: 0,
                room: Arc::new(Semaphore::new(AT_ONCE)),
                met,
                events: &events,
            };
            seek.goes_on(&mut orders, meets).await;
            seek.rests().await;
        });
        if let Err(why) = came {
            let _ = events.send(if is_paired {
                Event::Left(why)
            } else {
                Event::NotPaired(why)
            });
        }
    }
}

/// Says of what is asked for that nobody is there to give it.
fn not_there(asked: Order, events: &UnboundedSender<Event>) {
    let why = NOT_THERE.to_owned();
    let _ = match asked {
        Order::Ask(number, _) => events.send(Event::Given(number, Err(why))),
        Order::Put(number, _) => events.send(Event::IsPut(number, Err(why))),
        _ => Ok(()),
    };
}

struct Seek<'a> {
    data: &'a Path,
    net: Net,
    goal: Goal,
    endpoint: Option<net::Phone>,
    /// When the endpoint asks no more how it is seen from outside.
    quiet_at: Option<Instant>,
    line: Option<Line<ToComputer>>,
    /// The try that is under way, by its number.
    tries: Option<(u64, AbortHandle)>,
    /// How many failed since the line was there, or since the user asked.
    failed: usize,
    /// The next try begins with an endpoint of its own.
    anew: bool,
    /// When the next try is due.
    again: Option<Instant>,
    /// By when the computer has to show that it is there, and how many packets
    /// had come from it before.
    asked: Option<(Instant, u64)>,
    /// What was told last of why it is not there.
    told: Option<String>,
    gauge: Gauge,
    /// The number given last, to a try or a line.
    last: u64,
    room: Arc<Semaphore>,
    met: Sender<Met>,
    events: &'a UnboundedSender<Event>,
}

impl Seek<'_> {
    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Goes on until the phone is to rest, or has nothing to look for.
    async fn goes_on(&mut self, orders: &mut UnboundedReceiver<Order>, mut meets: Receiver<Met>) {
        let mut looks_at = Instant::now();
        loop {
            let looks = self.line.is_some().then_some(looks_at);
            let asked = self.asked.map(|(until, _)| until);
            let due = [looks, asked, self.again, self.quiet_at]
                .into_iter()
                .flatten()
                .min();
            let sleeps = async {
                match due {
                    Some(at) => sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            let goes_on = tokio::select! {
                order = orders.recv() => match order {
                    None | Some(Order::Rest) => false,
                    Some(order) => {
                        looks_at = Instant::now();
                        self.does(order).await;
                        true
                    }
                },
                Some(met) = meets.recv() => {
                    looks_at = looks_at.min(Instant::now() + LOOKS);
                    self.meets(met)
                }
                () = sleeps => {
                    let now = Instant::now();
                    let mut goes_on = true;
                    if self.again.is_some_and(|at| at <= now) {
                        self.again = None;
                        goes_on = self.tries().await;
                    }
                    if self.quiet_at.is_some_and(|at| at <= now) {
                        self.quiet_at = None;
                        if let Some(phone) = &self.endpoint {
                            phone.is_quiet().await;
                        }
                    }
                    if looks_at <= now || asked.is_some_and(|at| at <= now) {
                        looks_at = now + if self.goal.eager { LOOKS } else { LOOKS_ASIDE };
                        if self.endpoint.as_ref().is_some_and(net::Phone::has_moved) {
                            self.follows().await;
                        }
                        self.looks(now);
                    }
                    goes_on
                }
            };
            if !goes_on {
                return;
            }
        }
    }

    /// Finds out in which network the phone is. In another one the line begins
    /// anew.
    async fn follows(&mut self) {
        let Some(phone) = &mut self.endpoint else {
            return;
        };
        if !phone.looks_around().await {
            return;
        }
        self.quiet_at = Some(Instant::now() + LOOKS_AROUND);
        if let Some(line) = self.line.take() {
            line.cut(REPLACED);
            self.asked = None;
            self.anew = true;
            self.again = Some(Instant::now());
            self.tell(Event::Left(MOVED.to_owned()));
        }
    }

    async fn does(&mut self, order: Order) {
        match order {
            Order::Pair(code, name) => {
                self.leaves();
                self.goal = Goal::pairs(code, name);
                self.again = Some(Instant::now());
            }
            Order::Reach { computer, eager } => {
                if computer.key != self.goal.computer.key {
                    self.leaves();
                }
                self.goal = Goal {
                    computer,
                    eager,
                    pairs: None,
                };
                self.anew = self.line.is_none() && self.failed > 0;
                self.failed = 0;
                self.told = None;
                self.follows().await;
                if let Some(line) = &self.line {
                    line.say_own(Own::There);
                    self.gauge.looks(&line.connection, Instant::now());
                    let until = Instant::now() + ANSWER_TIME;
                    self.asked = Some((until, self.gauge.packets_came()));
                } else if self.anew || self.tries.is_none() {
                    if let Some((_, tries)) = self.tries.take() {
                        tries.abort();
                    }
                    self.again = Some(Instant::now());
                }
            }
            Order::Tell(what) => {
                if let Some(line) = &self.line {
                    line.say(what);
                }
            }
            asked @ (Order::Ask(..) | Order::Put(..)) => {
                let Some(line) = &self.line else {
                    return not_there(asked, self.events);
                };
                let (connection, events) = (line.connection.clone(), self.events.clone());
                let room = Arc::clone(&self.room);
                tokio::spawn(async move {
                    let _ = events.send(match asked {
                        Order::Ask(number, want) => {
                            let given = asks(&connection, &room, Own::Want(want), &[]).await;
                            Event::Given(number, given)
                        }
                        Order::Put(number, path) => {
                            Event::IsPut(number, puts(&connection, &room, path).await)
                        }
                        _ => return,
                    });
                });
            }
            Order::Rest => unreachable!("the loop ends with it"),
        }
    }

    /// Forgets the computer it was in touch with.
    fn leaves(&mut self) {
        if let Some(line) = self.line.take() {
            line.cut(REPLACED);
        }
        if let Some((_, tries)) = self.tries.take() {
            tries.abort();
        }
        self.asked = None;
        self.told = None;
        self.failed = 0;
        self.again = None;
    }

    /// Tries once to come in. Whether there is still something to look for.
    async fn tries(&mut self) -> bool {
        let often = self.failed > 0 && self.failed.is_multiple_of(ANEW);
        let anew = std::mem::take(&mut self.anew) || often;
        let relay = &self.goal.computer.place.relay;
        let old = self.endpoint.take_if(|made| anew || made.relay != *relay);
        if let Some(old) = old {
            tokio::spawn(async move { timeout(super::CLOSE_TIME, old.endpoint.close()).await });
        }
        if self.endpoint.is_none() {
            let made = match net::key(self.data) {
                Ok(key) => net::phone(self.net, key, relay.clone()).await,
                Err(why) => Err(why),
            };
            match made {
                Ok(made) => self.endpoint = Some(made),
                // It is this phone's own trouble, which the user is to hear of.
                Err(why) if self.goal.pairs.is_some() => {
                    self.tell(Event::NotPaired(why));
                    return false;
                }
                Err(why) => {
                    self.fails(why);
                    return true;
                }
            }
            self.quiet_at = Some(Instant::now() + LOOKS_AROUND);
        }
        let Some(made) = &self.endpoint else {
            return true;
        };
        let endpoint = made.endpoint.clone();
        let Computer { key, place, .. } = &self.goal.computer;
        let Ok(id) = EndpointId::from_bytes(&key.0) else {
            self.fails(AWAY.to_owned());
            return true;
        };
        let relay = place.relay.as_ref().and_then(|relay| relay.parse().ok());
        let ips = place
            .addresses
            .iter()
            .map(|at| iroh::TransportAddr::Ip(*at));
        let at = EndpointAddr::from_parts(id, ips.chain(relay.map(iroh::TransportAddr::Relay)));
        let (secret, name) = match &self.goal.pairs {
            Some((secret, name, _)) => (Some(in_digits(&secret.0)), name.clone()),
            None => (None, String::new()),
        };
        let most = if self.goal.eager {
            TRY_TIME
        } else {
            TRY_TIME_ASIDE
        };
        self.last += 1;
        let (number, met) = (self.last, self.met.clone());
        let task = tokio::spawn(async move {
            let tried = timeout(most, comes_in(&endpoint, at, Own::Line { secret, name })).await;
            let tried = tried.unwrap_or_else(|_| Err(Refusal::Failed(AWAY.to_owned())));
            let _ = met.send(Met::Tried(number, tried)).await;
        });
        self.tries = Some((number, task.abort_handle()));
        true
    }

    /// It is not there, for this reason: when it is looked for next.
    fn fails(&mut self, why: String) {
        if self.goal.pairs.is_none() && self.told.as_ref() != Some(&why) {
            self.told = Some(why.clone());
            self.tell(Event::Left(why));
        }
        let again: &[u64] = if self.goal.eager {
            &AGAIN
        } else {
            &AGAIN_ASIDE
        };
        let wait = Duration::from_secs(again[self.failed.min(again.len() - 1)]);
        self.failed += 1;
        self.again = Some(Instant::now() + wait.max(FORGETS));
    }

    /// Whether there is still something to look for.
    fn meets(&mut self, met: Met) -> bool {
        match met {
            Met::Tried(number, tried) => {
                if self.tries.as_ref().is_none_or(|(of, _)| *of != number) {
                    return true;
                }
                self.tries = None;
                match tried {
                    Ok(tried) => self.is_in(tried),
                    Err(Refusal::Refused) => {
                        self.tell(match self.goal.pairs {
                            Some(_) => Event::NotPaired(OLD_CODE.to_owned()),
                            None => Event::Refused,
                        });
                        return false;
                    }
                    Err(Refusal::Failed(why)) => {
                        if let Some((.., until)) = self.goal.pairs
                            && until <= Instant::now()
                        {
                            self.tell(Event::NotPaired(why));
                            return false;
                        }
                        // The try itself was the first one.
                        self.failed = self.failed.max(1);
                        self.fails(why);
                    }
                }
            }
            Met::Heard(number, heard) => {
                let Some(line) = self.line.take_if(|line| line.number == number) else {
                    return true;
                };
                match heard {
                    Heard::Over => {
                        let why = why_closed(&line.connection);
                        line.cut(CLOSED);
                        if why == Some(REFUSED) {
                            self.tell(Event::Refused);
                            return false;
                        }
                        self.lost(if why == Some(CLOSED) { WENT } else { LOST });
                        return true;
                    }
                    Heard::Said(what) => self.tell(Event::Told(what)),
                    Heard::Own(Own::Here) => self.asked = None,
                    Heard::Own(Own::There) => line.say_own(Own::Here),
                    Heard::Own(Own::Found(place)) => self.found(place),
                    Heard::Own(_) => {}
                }
                self.line = Some(line);
            }
        }
        true
    }

    fn is_in(&mut self, tried: Tried) {
        self.last += 1;
        let connection = tried.connection;
        let line = Line::new(
            self.last,
            connection,
            tried.streams,
            self.met.clone(),
            Met::Heard,
        );
        self.line = Some(line);
        self.failed = 0;
        self.told = None;
        self.again = None;
        self.gauge.begins();
        if self.goal.pairs.take().is_some() {
            self.goal.computer.place = known(tried.place, &self.goal.computer.place);
            self.tell(Event::Paired(self.goal.computer.clone()));
            self.tell(Event::Came);
        } else {
            self.tell(Event::Came);
            self.found(tried.place);
        }
    }

    fn found(&mut self, place: Place) {
        let place = known(place, &self.goal.computer.place);
        if place != self.goal.computer.place {
            self.goal.computer.place = place.clone();
            self.tell(Event::Found(place));
        }
    }

    /// The line that was there is gone.
    fn lost(&mut self, why: &str) {
        self.asked = None;
        self.failed = 0;
        self.anew = self.goal.eager;
        self.fails(why.to_owned());
    }

    fn looks(&mut self, now: Instant) {
        let Some(line) = &self.line else { return };
        if let Some(way) = self.gauge.looks(&line.connection, now) {
            self.tell(Event::Way(way));
        }
        let mut is_gone = self.goal.eager && self.gauge.silent_for(now) >= SILENCE;
        if let Some((until, before)) = self.asked {
            if self.gauge.packets_came() > before {
                self.asked = None;
            } else if until <= now {
                is_gone = true;
            }
        }
        if is_gone && let Some(line) = self.line.take() {
            line.cut(REPLACED);
            self.lost(LOST);
        }
    }

    /// Leaves the network.
    async fn rests(mut self) {
        if let Some((_, tries)) = self.tries.take() {
            tries.abort();
        }
        if let Some(line) = self.line.take() {
            let _ = line.ends(CLOSED).await;
        }
        if let Some(made) = self.endpoint.take() {
            let _ = timeout(super::CLOSE_TIME, made.endpoint.close()).await;
        }
    }
}

/// Where it is found, by what it told now. That it reaches no relay for a moment
/// says nothing of where it will be.
fn known(told: Place, before: &Place) -> Place {
    Place {
        relay: told.relay.or_else(|| before.relay.clone()),
        addresses: told.addresses,
    }
}

/// Connects and says who is there.
async fn comes_in(endpoint: &Endpoint, at: EndpointAddr, first: Own) -> Result<Tried, Refusal> {
    let away = || Refusal::Failed(AWAY.to_owned());
    let connection = endpoint.connect(at, ALPN).await.map_err(|error| {
        log::debug!("the computer is not reached: {error:#}");
        away()
    })?;
    let said = async {
        let (mut send, mut recv) = connection.open_bi().await.ok()?;
        send.write_all(&frames::own(&first)).await.ok()?;
        match frames::read::<ToPhone>(&mut recv, MOST_FIRST).await.ok()? {
            Frame::Own(Own::In(place)) => Some(((send, recv), place)),
            _ => None,
        }
    };
    let Some((streams, place)) = said.await else {
        return Err(match why_closed(&connection) {
            Some(REFUSED) => Refusal::Refused,
            _ => away(),
        });
    };
    Ok(Tried {
        connection,
        streams,
        place,
    })
}

/// Says this on a stream of its own, with these bytes behind it, and takes what
/// is answered.
async fn asks(
    connection: &Connection,
    room: &Semaphore,
    what: Own,
    bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let _room = room.acquire().await.map_err(|error| error.to_string())?;
    let lost = || LOST.to_owned();
    let (mut send, mut recv) = connection.open_bi().await.map_err(|_| lost())?;
    send.write_all(&frames::own(&what))
        .await
        .map_err(|_| lost())?;
    send.write_all(bytes).await.map_err(|_| lost())?;
    let _ = send.finish();
    if !bytes.is_empty() {
        // How long that takes is up to the network.
        let _ = send.stopped().await;
    }
    let mut answer = Vec::new();
    loop {
        let more = timeout(GIVE_TIME, recv.read_chunk(256 * 1024)).await;
        let more = more.map_err(|_| "The computer did not answer.".to_owned())?;
        let Some(more) = more.map_err(|_| lost())? else {
            break;
        };
        answer.extend_from_slice(&more);
        if answer.len() > MOST_FILE + 1 {
            return Err("It is too large for the phone.".to_owned());
        }
    }
    match answer.split_first() {
        Some((&GIVEN, _)) => {
            answer.remove(0);
            Ok(answer)
        }
        Some((_, why)) => Err(String::from_utf8_lossy(why).into_owned()),
        None => Err(lost()),
    }
}

async fn puts(connection: &Connection, room: &Semaphore, path: PathBuf) -> Result<String, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.into_owned();
    let read = tokio::task::spawn_blocking(move || {
        let unread = |error: std::io::Error| format!("The file could not be read: {error}.");
        let length = std::fs::metadata(&path).map_err(unread)?.len();
        if length > MOST_FILE as u64 {
            return Err("The file is larger than 40 MB.".to_owned());
        }
        std::fs::read(&path).map_err(unread)
    });
    let bytes = read.await.map_err(|error| error.to_string())??;
    let length = bytes.len() as u64;
    let path = asks(connection, room, Own::Put { name, length }, &bytes).await?;
    Ok(String::from_utf8_lossy(&path).into_owned())
}
