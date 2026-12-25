//! The line to the user's computer, on a phone ([`crate::remote`]): what runs it
//! is told whether the computer is to be reached at all, and what the line tells
//! goes to the model, all of a frame at once. What is said on it is the model's
//! ([`crate::model::computer`]).
//!
//! It is there while the user looks at the app, and in the background for as
//! long as the app is to keep in touch. A computer that is not there is looked
//! for at once as the user comes back or the network changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nsh_core::element::desktop::on_app_quit;
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use super::pictures::looked;
use super::{CLOCK_TICK, FRAME, Store};
use crate::files::names::Names;
use crate::model::computer::{self, Heard, Message as ComputerMessage, Order};
use crate::model::hints::{self, Message as HintMessage, There};
use crate::model::{Effect, Message, ProjectId, ThreadId, select};
use crate::pictures::{self, Found};
use crate::remote::link::phone::{Event, Order as LineOrder};
use crate::remote::wire::{SPEAKS, ToComputer, Want};
use crate::{device, storage};

/// How long the app is in the background before it lets go of the line, where
/// nothing keeps it.
const RESTS: Duration = Duration::from_secs(30);
/// How long the app stays in touch once no agent works any more: that one
/// finished or failed is told a moment after it did ([`crate::model::news`]), and
/// a phone whose screen is off hears nothing by then unless it is kept awake.
const LINGERS: Duration = Duration::from_secs(20);
/// How often the copy is kept at the most, which is a hundred kilobytes, while
/// the user looks at the app.
const COPY_KEEPS: Duration = Duration::from_secs(30);
/// How long nothing more is to be typed after an `@` before the computer is
/// asked for names.
const TYPED: Duration = Duration::from_millis(150);

/// The longer side of a picture as it is asked for, at the most: that of the
/// screen of a phone, about.
const MOST_PIXELS: u32 = 1_600;

type Answer = Result<Vec<u8>, String>;

/// The line, as the store has it.
#[derive(Default)]
pub(super) struct Reached {
    orders: Option<UnboundedSender<LineOrder>>,
    /// What was asked for beside the line, by its number.
    asked: HashMap<u64, oneshot::Sender<Answer>>,
    last: u64,
    /// The computer is looked for.
    looks: bool,
    /// The copy is another than the one that is kept, which is of this time.
    is_new: bool,
    kept: Option<Instant>,
}

impl Store {
    /// Whether this app is a phone's.
    pub(super) fn is_a_phones(&self) -> bool {
        self.peek(|model| model.computer.is_some())
    }

    /// In place of all that the store of a computer runs.
    pub(super) fn run_on_a_phone(&self) {
        let store = *self;
        set_interval(CLOCK_TICK, move || {
            store.read_clock();
            store.end_snoozes();
            store.keep_copy(false);
        });
        on_app_quit(move || {
            store.keep_copy(true);
            store.keep_all()
        });
        let line = self.carrier.get().phone(data_dir().unwrap_or_default());
        self.reached_by.with(|of| of.orders = Some(line.orders));
        spawn(self.hear_computer(line.events));
        self.reach_computer();
        spawn(async move {
            loop {
                let link = device::next_link().await;
                store.dispatch(Message::Computer(ComputerMessage::LinkFollowed(link)));
            }
        });
    }

    /// How many agents work, for as long as the app is to go on in the background.
    pub(crate) fn stays_in_touch(&self) -> Memo<Option<usize>> {
        let at_work = self.select(select::stays_in_touch);
        let rests = self.select(select::rests_with_the_agents);
        let lingers = signal(false);
        let ended = stored(0_u64);
        effect(move || {
            let works = at_work.get().is_some();
            let mine = ended.with(|ended| {
                *ended += 1;
                *ended
            });
            if works {
                lingers.set(true);
                return;
            }
            set_timeout(LINGERS, move || {
                if ended.get() == mine {
                    lingers.set(false);
                }
            });
        });
        computed(move || {
            let lingers = lingers.get() && rests.get();
            at_work.get().or(lingers.then_some(0))
        })
    }

    /// Whether the line is to stay while the app is in the background.
    pub(crate) fn keeps_in_touch(&self, keeps: bool) {
        self.keeps_in_touch.set(keeps);
    }

    /// Has the computer looked for whenever it is to be.
    fn reach_computer(&self) {
        let store = *self;
        let in_front = computed(|| lifecycle() != Lifecycle::Background);
        let keeps = self.keeps_in_touch;
        let rests = signal(false);
        let left = stored(0_u64);
        effect(move || {
            let stays = in_front.get() || keeps.get();
            let mine = left.with(|left| {
                *left += 1;
                *left
            });
            if stays {
                rests.set(false);
                return;
            }
            set_timeout(RESTS, move || {
                if left.get() == mine {
                    rests.set(true);
                }
            });
        });
        effect(move || {
            if !in_front.get() {
                // The system may end the app there without a word.
                untracked(|| {
                    store.keep_copy(true);
                    store.save();
                });
            }
        });
        let known = self.select(computer::reached);
        let pairs = self.select(computer::is_pairing);
        effect(move || {
            let (known, rests, eager) = (known.get(), rests.get(), in_front.get());
            // Another way may be there, or none.
            network();
            wake_count();
            // The line has one thing to do, and is told as that is over.
            if pairs.get() {
                return;
            }
            untracked(|| {
                let computer = store.peek(|model| model.computer.as_ref()?.paired.clone());
                let computer = computer.filter(|_| known.is_some() && !rests);
                let looked = store
                    .reached_by
                    .with(|of| std::mem::replace(&mut of.looks, computer.is_some()));
                match computer {
                    Some(computer) => store.tell_line(LineOrder::Reach { computer, eager }),
                    None if looked => store.tell_line(LineOrder::Rest),
                    None => {}
                }
            });
        });
    }

    fn tell_line(&self, order: LineOrder) {
        // Nobody takes it in any more as the app ends.
        self.reached_by.with(|of| {
            if let Some(orders) = &of.orders {
                let _ = orders.send(order);
            }
        });
    }

    async fn hear_computer(self, mut events: UnboundedReceiver<Event>) {
        while let Some(first) = events.recv().await {
            let mut heard = Vec::new();
            let mut next = Some(first);
            while let Some(event) = next {
                heard.extend(self.hear_event(event));
                next = events.try_recv().ok();
            }
            if !heard.is_empty() {
                self.dispatch(Message::Computer(ComputerMessage::Heard(heard)));
            }
            timer(FRAME).await;
        }
    }

    /// What the event is to the model, if anything.
    fn hear_event(&self, event: Event) -> Option<Heard> {
        Some(match event {
            Event::Paired(computer) => Heard::Paired(computer),
            Event::NotPaired(why) => Heard::NotPaired(why),
            Event::Came => Heard::Came,
            Event::Way(way) => Heard::Way(way),
            Event::Found(place) => Heard::Found(place),
            Event::Left(why) => {
                // Who asked hears that there is no answer.
                self.reached_by.with(|of| of.asked.clear());
                Heard::Left(why)
            }
            Event::Refused => Heard::Refused,
            Event::Told(told) => Heard::Told(told),
            Event::IsPut(number, put) => Heard::IsPut(number, put),
            Event::Given(number, answer) => {
                let asked = self.reached_by.with(|of| of.asked.remove(&number))?;
                // Whoever asked may be gone.
                let _ = asked.send(answer);
                return None;
            }
        })
    }

    /// Asks the computer for something beside the line. The answer is an error
    /// too where the line goes meanwhile.
    pub(super) fn ask_computer(&self, want: Want) -> impl Future<Output = Answer> + use<> {
        let there = self.peek(computer::is_there);
        let answer = there.then(|| {
            let (answers, answer) = oneshot::channel();
            let number = self.reached_by.with(|of| {
                of.last += 1;
                of.asked.insert(of.last, answers);
                of.last
            });
            self.tell_line(LineOrder::Ask(number, want));
            answer
        });
        async move {
            const AWAY: &str = "The computer is not there.";
            match answer {
                Some(answer) => answer.await.unwrap_or_else(|_| Err(AWAY.to_owned())),
                None => Err(AWAY.to_owned()),
            }
        }
    }

    pub(super) fn order_computer(&self, order: Order) {
        let store = *self;
        match order {
            Order::Pair(code) => self.tell_line(LineOrder::Pair(*code, device::name())),
            Order::Forget => {
                self.reached_by.with(|of| of.is_new = false);
                storage::forget_computer();
                close_all_notifications();
                if let Some(folder) = pictures_in() {
                    // There may be none.
                    drop(blocking(move || drop(fs::remove_dir_all(folder))));
                }
            }
            Order::Greet => self.tell_line(LineOrder::Tell(ToComputer::Hello {
                app: env!("CARGO_PKG_VERSION").to_owned(),
                name: device::name(),
                speaks: SPEAKS,
            })),
            Order::Tell(told) => self.tell_line(LineOrder::Tell(told)),
            Order::Put(number, file) => self.tell_line(LineOrder::Put(number, file.into())),
            Order::AskEntry(thread, entry) => {
                let answer = self.ask_computer(Want::Entry {
                    thread: thread.0,
                    entry: entry.0,
                });
                spawn(async move {
                    let whole = answer.await.and_then(|bytes| {
                        serde_json::from_slice(&bytes).map_err(|error| error.to_string())
                    });
                    let whole = Heard::Whole(thread, entry, whole.map(Box::new));
                    store.dispatch(Message::Computer(ComputerMessage::Heard(vec![whole])));
                });
            }
            Order::Keep => {
                if let Some(kept) = self.peek(|model| model.kept_of_computer()) {
                    self.is_kept(storage::save_computer(&kept));
                }
            }
            Order::KeepCopy => self.reached_by.with(|of| of.is_new = true),
            Order::Notify(thread, notice) => device::notify(thread, &notice),
            Order::TakeBack(thread) => device::take_back(thread),
        }
    }

    /// Keeps the documents, if they are others: now, or once it is time.
    fn keep_copy(&self, now: bool) {
        let is_time = self.reached_by.with(|of| {
            let at = nsh_core::time::now();
            let late = |kept| at.saturating_duration_since(kept) >= COPY_KEEPS;
            let is_time = of.is_new && (now || of.kept.is_none_or(late));
            if is_time {
                of.is_new = false;
                of.kept = Some(at);
            }
            is_time
        });
        if is_time {
            let kept = self.peek(|model| model.copy_of_computer().map(storage::save_copy));
            self.is_kept(kept.unwrap_or(Ok(())));
        }
    }

    /// Leaves out what is the computer's to do, and does what a phone does in
    /// another way.
    pub(super) fn on_a_phone(&self, effects: Vec<Effect>) -> Vec<Effect> {
        let does = |effect: &Effect| {
            match effect {
                // Only the computer knows them: they are asked for as something
                // is typed.
                Effect::ListNames(project, _) => self.no_names(*project),
                Effect::FindNames => self.find_names_there(),
                Effect::CheckPath(_, path) => {
                    let nothing = HintMessage::Checked(path.clone(), There::Nothing);
                    self.dispatch(Message::Hints(nothing));
                }
                _ => return effect.is_a_phones(),
            }
            false
        };
        effects.into_iter().filter(does).collect()
    }

    /// The picture at `address` in a text of the thread, from the computer, once:
    /// it stays in the app's cache. None while the computer is not there, and it
    /// is asked for again as it is.
    pub(super) async fn picture_there(
        self,
        thread: ThreadId,
        address: SharedString,
        was_broken: bool,
    ) -> Option<Result<Found, String>> {
        let computer = self.peek(computer::reached)?;
        let Some(folder) = pictures_in() else {
            return Some(Err("This phone gives the app no folder.".to_owned()));
        };
        let name = format!("{} {} {address}", String::from(computer), thread.0);
        let name = Sha256::digest(name.as_bytes());
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let file = folder.join(name);
        let kept = file.clone();
        if !was_broken && let Ok(found) = looked(false, move || look_in(&kept)).await {
            return Some(Ok(found));
        }
        let wanted = self.ask_computer(Want::Picture {
            thread: thread.0,
            address: address.to_string(),
            most: MOST_PIXELS,
        });
        let bytes = match wanted.await {
            Ok(bytes) => bytes,
            Err(_) if !self.peek(computer::is_there) => return None,
            Err(why) => return Some(Err(why)),
        };
        let keep = move || {
            // Whole or not at all: the app may end meanwhile.
            let part = file.with_extension("part");
            let kept = fs::create_dir_all(&folder)
                .and_then(|()| fs::write(&part, bytes))
                .and_then(|()| fs::rename(&part, &file));
            kept.map_err(|error| error.to_string())?;
            look_in(&file)
        };
        Some(looked(was_broken, keep).await)
    }

    fn no_names(&self, project: ProjectId) {
        let folder = self.peek(|model| Some(model.project(project)?.folder.clone()));
        for message in [
            HintMessage::Listed(project, folder.unwrap_or_default(), Arc::default()),
            HintMessage::ListEnded(project),
        ] {
            self.dispatch(Message::Hints(message));
        }
    }

    fn find_names_there(&self) {
        let store = *self;
        spawn(async move {
            let Some((names, query)) = store.peek(hints::wanted) else {
                return;
            };
            timer(TYPED).await;
            let still = store.peek(hints::wanted);
            if still.is_none_or(|(of, typed)| !Arc::ptr_eq(&of, &names) || typed != query) {
                return;
            }
            let Some(project) = store.peek(hints::typed_in_project) else {
                return;
            };
            let want = Want::Names {
                project: project.0,
                typed: query.clone(),
            };
            let found = store.ask_computer(want).await.and_then(|bytes| {
                serde_json::from_slice::<Vec<String>>(&bytes).map_err(|error| error.to_string())
            });
            match found {
                Ok(paths) => {
                    let hits = Names::new(paths).find(&query);
                    let found = HintMessage::Found { names, query, hits };
                    store.dispatch(Message::Hints(found));
                }
                Err(why) => log::info!("618code: no names are known: {why}"),
            }
        });
    }
}

/// Where the pictures are that were on the computer.
fn pictures_in() -> Option<PathBuf> {
    Some(device::cache_dir()?.join("pictures"))
}

fn look_in(file: &Path) -> Result<Found, String> {
    pictures::look(&file.to_string_lossy(), None, None)
}

#[cfg(test)]
mod tests;
