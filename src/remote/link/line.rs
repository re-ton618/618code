//! A connection between a phone and the computer as either end holds it: what is
//! to be said waits in order and is sent by a task of its own, another reads what
//! comes, and the loop that owns the line only hears of it.

use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::mpsc::{Sender, UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::timeout;

use super::Way;
use super::frames::{self, Ended, Frame, MOST, Own};
use super::net::{DIRECT_WINDOW, RELAYED_WINDOW};

/// Why a connection was closed, as its other end reads it. The phone is not let
/// in, or not any more:
pub(super) const REFUSED: u32 = 1;
/// The app is, or has nothing on the network from now on.
pub(super) const CLOSED: u32 = 2;
/// The same phone came in anew, or looks for another way.
pub(super) const REPLACED: u32 = 3;
/// What came is nothing this app says.
const UNFIT: u32 = 4;

/// How long the last words have to get there before the line is cut.
const LAST_WORDS: Duration = Duration::from_secs(1);
/// How often it is told how long something takes and how much went over the line;
/// and from how many bytes on that is worth telling.
const TOLD_EVERY: Duration = Duration::from_secs(5);
const WORTH_TELLING: u64 = 2 * 1024;
/// What is around each packet on its way, in bytes: its addresses, or those and
/// what the relay's connection puts around it.
const AROUND: u64 = 28;
const AROUND_RELAYED: u64 = 110;

enum Out<T> {
    Own(Own),
    Said(T),
    End,
}

/// What is heard on a line.
pub(super) enum Heard<T> {
    Own(Own),
    Said(T),
    /// Nothing more: it is over.
    Over,
}

pub(super) struct Line<T> {
    /// Tells it from the lines before.
    pub(super) number: u64,
    pub(super) connection: Connection,
    out: UnboundedSender<Out<T>>,
    writes: JoinHandle<()>,
    /// What hears the other end.
    hears: Vec<AbortHandle>,
}

impl<T: Serialize + Send + 'static> Line<T> {
    /// Takes up the stream both speak on. What is heard goes to `to`, under
    /// this number.
    pub(super) fn new<Said, M>(
        number: u64,
        connection: Connection,
        (send, recv): (SendStream, RecvStream),
        to: Sender<M>,
        met: fn(u64, Heard<Said>) -> M,
    ) -> Self
    where
        Said: DeserializeOwned + Send + 'static,
        M: Send + 'static,
    {
        let (out, waits) = unbounded_channel();
        // Before the pictures.
        let _ = send.set_priority(1);
        let writes = tokio::spawn(write(send, waits));
        let reads = read(recv, connection.clone(), move |heard| {
            let to = to.clone();
            async move { to.send(met(number, heard)).await.is_ok() }
        });
        let hears = vec![tokio::spawn(reads).abort_handle()];
        Self {
            number,
            connection,
            out,
            writes,
            hears,
        }
    }

    pub(super) fn also_hears(&mut self, task: AbortHandle) {
        self.hears.push(task);
    }

    pub(super) fn say(&self, what: T) {
        // A line that is over says so itself.
        let _ = self.out.send(Out::Said(what));
    }

    pub(super) fn say_own(&self, own: Own) {
        let _ = self.out.send(Out::Own(own));
    }

    /// Hears nothing any more, and is cut once all was said.
    pub(super) fn ends(self, why: u32) -> JoinHandle<()> {
        for task in &self.hears {
            task.abort();
        }
        let _ = self.out.send(Out::End);
        tokio::spawn(async move {
            let _ = timeout(LAST_WORDS, self.writes).await;
            self.connection.close(VarInt::from_u32(why), b"");
        })
    }

    pub(super) fn cut(self, why: u32) {
        for task in &self.hears {
            task.abort();
        }
        self.connection.close(VarInt::from_u32(why), b"");
    }
}

async fn write<T: Serialize>(mut send: SendStream, mut waits: UnboundedReceiver<Out<T>>) {
    while let Some(out) = waits.recv().await {
        let frame = match out {
            Out::Own(own) => frames::own(&own),
            Out::Said(what) => match frames::said(&what) {
                Ok(frame) => frame,
                Err(why) => {
                    log::error!("the link could not send something: {why}");
                    continue;
                }
            },
            Out::End => {
                if send.finish().is_ok() {
                    let _ = send.stopped().await;
                }
                return;
            }
        };
        if send.write_all(&frame).await.is_err() {
            return;
        }
    }
}

async fn read<T: DeserializeOwned, Told: Future<Output = bool>>(
    mut recv: RecvStream,
    connection: Connection,
    to: impl Fn(Heard<T>) -> Told,
) {
    loop {
        let heard = match frames::read(&mut recv, MOST).await {
            Ok(Frame::Own(own)) => Heard::Own(own),
            Ok(Frame::Said(said)) => Heard::Said(said),
            Ok(Frame::Unknown) => continue,
            Err(Ended::Unfit) => {
                log::error!("the link ends a line: what came was out of bounds");
                connection.close(VarInt::from_u32(UNFIT), b"");
                break;
            }
            Err(Ended::Over) => break,
        };
        if !to(heard).await {
            return;
        }
    }
    // The other end says why just after.
    if timeout(LAST_WORDS, connection.closed()).await.is_err() {
        connection.close(VarInt::from_u32(CLOSED), b"");
    }
    to(Heard::Over).await;
}

/// Why the other end closed the connection, if it was that one.
pub(super) fn why_closed(connection: &Connection) -> Option<u32> {
    match connection.close_reason()? {
        ConnectionError::ApplicationClosed(closed) => {
            closed.error_code.into_inner().try_into().ok()
        }
        _ => None,
    }
}

/// How the two are in touch, over all lines to the same one.
#[derive(Debug, Default)]
pub(super) struct Gauge {
    way: Way,
    told: Option<(Way, Instant)>,
    /// What this line had carried as it was looked at last.
    seen: Seen,
    /// Which way this line takes in as much at once as is good for.
    window_for: Option<bool>,
    /// When something came last.
    heard_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    sent: u64,
    came: u64,
    packets_sent: u64,
    packets_came: u64,
}

impl Gauge {
    /// A new line, which is to be told of at once.
    pub(super) fn begins(&mut self) {
        self.told = None;
        self.seen = Seen::default();
        self.window_for = None;
        self.heard_at = None;
    }

    /// How many packets came over this line.
    pub(super) fn packets_came(&self) -> u64 {
        self.seen.packets_came
    }

    /// For how long nothing came.
    pub(super) fn silent_for(&self, now: Instant) -> Duration {
        self.heard_at.map_or(Duration::ZERO, |at| now - at)
    }

    /// Looks at the line, and says what there is to tell.
    pub(super) fn looks(&mut self, connection: &Connection, now: Instant) -> Option<Way> {
        let paths = connection.paths();
        if let Some(path) = paths.iter().find(|path| path.is_selected()) {
            self.way.direct = path.is_ip();
            self.way.takes = path.rtt().as_millis().try_into().unwrap_or(u32::MAX);
        }
        let stats = connection.stats();
        let seen = Seen {
            sent: stats.udp_tx.bytes,
            came: stats.udp_rx.bytes,
            packets_sent: stats.udp_tx.datagrams,
            packets_came: stats.udp_rx.datagrams,
        };
        let before = std::mem::replace(&mut self.seen, seen);
        let around = if self.way.direct {
            AROUND
        } else {
            AROUND_RELAYED
        };
        let more = |now: u64, before| now.saturating_sub(before);
        self.way.sent +=
            more(seen.sent, before.sent) + around * more(seen.packets_sent, before.packets_sent);
        let packets = more(seen.packets_came, before.packets_came);
        self.way.came += more(seen.came, before.came) + around * packets;
        if packets > 0 || self.heard_at.is_none() {
            self.heard_at = Some(now);
        }
        let way = self.way;
        if self.window_for != Some(way.direct) {
            self.window_for = Some(way.direct);
            connection.set_receive_window(if way.direct {
                DIRECT_WINDOW
            } else {
                RELAYED_WINDOW
            });
        }
        let tells = self.told.is_none_or(|(told, at)| {
            let bytes = way.sent + way.came - told.sent - told.came;
            let slower = way.takes.abs_diff(told.takes) > 10 + told.takes / 5;
            way.direct != told.direct
                || now - at >= TOLD_EVERY && (bytes >= WORTH_TELLING || slower)
        });
        tells.then(|| {
            self.told = Some((way, now));
            way
        })
    }
}
