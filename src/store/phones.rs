//! The line to the user's phones ([`crate::remote`]), as the store runs it: who
//! may come in, what they are told and when, and what they ask for. What that is
//! and what comes of an act is the model's ([`crate::model::phones`]).
//!
//! A phone is told in time what is new, and at once what came of what the user
//! did on it. It is looked for only after something changed, and only while a
//! phone is there.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::{Picture, Store};
use crate::agent::Millis;
use crate::files::folders;
use crate::files::names::Names;
use crate::git;
use crate::instance::Call;
use crate::instance::said::{Pairing, Refusal, Why};
use crate::model::phones::tells::Telling;
use crate::model::phones::{self, MayCome, Message as PhoneMessage, Order, Shown};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{EntryId, Message, Model, ProjectId, ThreadId};
use crate::pictures;
use crate::remote::FROM_PHONES;
use crate::remote::link::computer::{Event, Order as LineOrder};
use crate::remote::link::{Carrier, Line, this_computer};
use crate::remote::pairing::{Key, Phone, Secret, called};
use crate::remote::wire::{Act, Entry, ToComputer, ToPhone, Want};

/// The least time between two looks at what is new for a phone: while the user
/// looks at it, while they do not, and for a while after they did something.
const IN_FRONT: Millis = 1_000;
const BEHIND: Millis = 2_000;
const ACTED: Millis = 250;
const ACTS_FOR: Millis = 5_000;
/// How long the names in a folder are good for while an `@` is typed.
const NAMES_KEEP: Millis = 10_000;
/// The answer where a phone asks for what it knew of.
const GONE: &str = "It is not there any more.";
/// The largest picture a phone gets: its longer side, and its bytes.
const MOST_PIXELS: u32 = 2_048;
const MOST_BYTES: usize = 600 * 1024;
/// The same where a relay passes it on: the public ones let some 47 KB through a
/// second, and the user is not to wait longer than for the text around it.
const MOST_RELAYED: usize = 160 * 1024;
/// How long the files that phones send stay: a thread may be told of one again.
const FILES_KEEP: Duration = Duration::from_hours(30 * 24);
/// How long a code may take to be there, for who asks from outside.
const CODE_TAKES: Duration = Duration::from_secs(20);

pub(super) struct Phones {
    orders: UnboundedSender<LineOrder>,
    /// Who may come in, as the line was told last, and the secret of the code.
    may_come: MayCome,
    secret: Option<Secret>,
    telling: Telling,
    paces: BTreeMap<Key, Pace>,
    /// When it is looked next for what is new.
    looks_at: Option<Millis>,
    /// The names in the folder that was looked in last, and when.
    names: Option<(SharedString, Millis, Arc<Names>)>,
    /// Who waits for a code outside the app.
    asked: Vec<Call>,
}

/// When a phone was last told, and when the user last did something on it.
#[derive(Default)]
struct Pace {
    told: Option<Millis>,
    acted: Option<Millis>,
}

impl Pace {
    /// When it may be told again.
    fn next(&self, in_front: bool) -> Millis {
        let Some(told) = self.told else {
            return 0;
        };
        let acts = self.acted.is_some_and(|at| told - at < ACTS_FOR);
        told + match in_front {
            _ if acts => ACTED,
            true => IN_FRONT,
            false => BEHIND,
        }
    }
}

impl Store {
    /// Runs the line for as long as the app is there. Nothing is on the network
    /// before a phone may come in.
    pub(super) fn run_phones(&self, carrier: &dyn Carrier) {
        let store = *self;
        let Some(data) = data_dir() else {
            // Without one a phone would not know this computer again.
            return log::error!("618code: there is no folder for its data: no phone can come in");
        };
        let from_phones = data.join(FROM_PHONES);
        drop(blocking(move || tidy(&from_phones)));
        let Line { orders, events } = carrier.computer(data);
        self.phones.replace(Some(Phones {
            orders,
            may_come: MayCome::default(),
            secret: None,
            telling: Telling::new(Self::epoch().unsigned_abs()),
            paces: BTreeMap::new(),
            looks_at: None,
            names: None,
            asked: Vec::new(),
        }));
        let may_come = self.select(phones::may_come);
        effect(move || {
            let may_come = may_come.get();
            untracked(|| store.let_in(may_come));
        });
        let code = self.select(|model| model.phones.code.clone());
        effect(move || {
            code.get();
            untracked(|| store.tell_code());
        });
        spawn(store.hear_phones(events));
    }

    fn with_phones<T>(&self, with: impl FnOnce(&mut Phones) -> T) -> Option<T> {
        self.phones.with(|phones| phones.as_mut().map(with))
    }

    fn phones_told(&self, message: PhoneMessage) {
        self.dispatch(Message::Phones(message));
    }

    /// Tells the line who may come in from now on.
    fn let_in(&self, now: MayCome) {
        self.with_phones(|of| {
            let before = std::mem::replace(&mut of.may_come, now.clone());
            for gone in before.paired.iter().filter(|key| !now.paired.contains(key)) {
                of.telling.left(*gone);
                let _ = of.orders.send(LineOrder::Tell(*gone, ToPhone::Unpaired));
            }
            if !now.any {
                if before.any {
                    of.telling.all_left();
                    // The line would let in who saw it as it opens again.
                    if of.secret.take().is_some() {
                        let _ = of.orders.send(LineOrder::Show(None));
                    }
                    let _ = of.orders.send(LineOrder::Close);
                }
                return;
            }
            let is_same = before.any && before.paired == now.paired && before.relay == now.relay;
            if !is_same {
                let _ = of.orders.send(LineOrder::Open {
                    phones: now.paired,
                    relay: now.relay.to_string(),
                });
            }
            if !before.any || before.code != now.code {
                of.secret = now.code.and_then(|_| secret());
                if before.code.is_some() || now.code.is_some() {
                    let _ = of.orders.send(LineOrder::Show(of.secret));
                }
            }
        });
    }

    /// Has another code made where the one there is holds no more.
    pub(super) fn renew_code(&self) {
        let now = self.now();
        if self.peek(|model| phones::code_is_over(model, now)) {
            self.phones_told(PhoneMessage::CodeOver);
        }
    }

    /// Has a code made for who asks outside the app, and tells it as it is
    /// there.
    pub(super) fn ask_code(&self, call: Call) {
        let refusal = if !self.peek(|model| model.settings.phones.on) {
            Some("Phone access is turned off in Settings, Phone.")
        } else if self.phones.with(|phones| phones.is_none()) {
            Some("618code has no folder for its data, so no phone can come in.")
        } else {
            None
        };
        if let Some(why) = refusal {
            return call.answer(Err::<(), _>(Refusal::new(Why::Refused, why)));
        }
        self.phones_told(PhoneMessage::CodeAsked);
        self.with_phones(|of| of.asked.push(call));
        let store = *self;
        self.owner.run(|| {
            set_timeout(CODE_TAKES, move || {
                let why = store.peek(|model| model.phones.trouble.clone());
                let why = why.unwrap_or_else(|| "No code could be made in time.".into());
                store.tell_asked(|| Err(Refusal::new(Why::Refused, why.as_str())));
            });
        });
    }

    fn tell_code(&self) {
        if let Shown::Code { text, until } = self.peek(|model| model.phones.code.clone()) {
            let until = untracked(|| self.epoch.get()) + until;
            self.tell_asked(|| {
                Ok(Pairing {
                    code: text.to_string(),
                    until: until / 1_000,
                })
            });
        }
    }

    fn tell_asked(&self, tells: impl Fn() -> Result<Pairing, Refusal>) {
        let asked = self.with_phones(|of| std::mem::take(&mut of.asked));
        for call in asked.unwrap_or_default() {
            call.answer(tells());
        }
    }

    /// Takes in what comes over the line.
    async fn hear_phones(self, mut events: UnboundedReceiver<Event>) {
        while let Some(event) = events.recv().await {
            if !self.closing.get() {
                self.hear_line(event);
            }
        }
    }

    fn hear_line(&self, event: Event) {
        match event {
            Event::Open(is_open) => {
                self.phones_told(PhoneMessage::Opened(is_open.map_err(Into::into)));
            }
            Event::Shown(code) => {
                // The one before it may be told late.
                if self.with_phones(|of| of.secret == Some(code.secret)) == Some(true) {
                    self.phones_told(PhoneMessage::CodeShown(code.to_string().into()));
                }
            }
            Event::Paired(key, name) => {
                let since = Self::epoch();
                self.phones_told(PhoneMessage::Paired(Phone {
                    key,
                    name,
                    since,
                    last_seen: since,
                }));
            }
            Event::Came(key) => {
                if !self.may_come(key) {
                    return;
                }
                let epoch = untracked(|| self.epoch.get());
                let told = self.with_phones(|of| {
                    of.paces.insert(key, Pace::default());
                    self.peek(|model| {
                        of.telling
                            .came(key, this_computer(), model, epoch, Self::epoch())
                    })
                });
                self.tell_phone(key, told.unwrap_or_default());
                self.phones_told(PhoneMessage::Came(key, Self::epoch()));
            }
            Event::Way(key, way) => self.phones_told(PhoneMessage::Way(key, way)),
            Event::Left(key) => {
                self.with_phones(|of| {
                    of.telling.left(key);
                    of.paces.remove(&key);
                });
                self.phones_told(PhoneMessage::Left(key, Self::epoch()));
            }
            Event::Told(key, told) if self.may_come(key) => self.hear_phone(key, told),
            Event::Wants(key, number, want) if self.may_come(key) => self.fetch(key, number, want),
            Event::Told(..) => {}
            Event::Wants(_, number, _) => {
                self.give(number, Err("This phone is not paired any more.".to_owned()));
            }
        }
    }

    /// The system's clock was set anew: the phones that are there go by it.
    pub(super) fn tell_phones_the_clock(&self) {
        let epoch = untracked(|| self.epoch.get());
        for phone in self.peek(|model| model.phones.there.keys().copied().collect::<Vec<_>>()) {
            let told = self.with_phones(|of| {
                self.peek(|model| {
                    of.telling
                        .clock_set(phone, this_computer(), model, epoch, Self::epoch())
                })
            });
            self.tell_phone(phone, told.unwrap_or_default());
        }
    }

    /// What was on its way as the user removed the phone is not heard.
    fn may_come(&self, key: Key) -> bool {
        let may = |of: &mut Phones| of.may_come.any && of.may_come.paired.contains(&key);
        self.with_phones(may) == Some(true)
    }

    fn hear_phone(&self, phone: Key, told: ToComputer) {
        let epoch = untracked(|| self.epoch.get());
        match told {
            ToComputer::Hello { name, .. } => {
                self.phones_told(PhoneMessage::Named(phone, called(&name)));
            }
            ToComputer::Looks { at, in_front } => {
                self.phones_told(PhoneMessage::Looks {
                    phone,
                    at: at.map(ThreadId),
                    in_front,
                });
                self.tell_news(phone, false);
            }
            ToComputer::Open { thread, has } => {
                let thread = ThreadId(thread);
                // One that works for another is followed only from its tab.
                let is_own = |model: &Model| Some(model.threads.get(&thread)?.parent.is_none());
                if self.peek(is_own) == Some(true) {
                    self.dispatch(Message::Threads(ThreadMessage::Shown(thread)));
                }
                self.with_phones(|of| {
                    self.peek(|model| of.telling.open(phone, model, thread, has))
                });
                self.tell_news(phone, false);
            }
            ToComputer::Earlier { thread } => {
                let thread = ThreadId(thread);
                let told = self.with_phones(|of| {
                    self.peek(|model| of.telling.earlier(phone, model, thread, epoch))
                });
                self.tell_phone(phone, told.unwrap_or_default());
            }
            ToComputer::Do { number, run, what } => {
                let now = self.now();
                let of_this_run = self.with_phones(|of| {
                    of.paces.entry(phone).or_default().acted = Some(now);
                    of.telling.run() == run
                });
                let of_this_run = of_this_run == Some(true);
                let did = move |act| PhoneMessage::Did {
                    phone,
                    number,
                    of_this_run,
                    act,
                };
                match what {
                    Act::AddFolder { path } => self.look_at_folder_of(phone, number, path, did),
                    what => self.phones_told(did(what)),
                }
            }
        }
    }

    /// Has the folder added that a phone names, if there is one: that is looked at
    /// off the UI's thread.
    fn look_at_folder_of(
        &self,
        phone: Key,
        number: u64,
        path: String,
        did: impl FnOnce(Act) -> PhoneMessage + 'static,
    ) {
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let folder = blocking(move || folders::whole(&path)).await;
                if !store.may_come(phone) {
                    return;
                }
                match folder.unwrap_or_else(|error| Err(error.to_string())) {
                    Ok(path) => store.phones_told(did(Act::AddFolder { path })),
                    Err(why) => store.order_phones(Order::Answer {
                        phone,
                        number,
                        came: Err(why),
                    }),
                }
            });
        });
    }

    pub(super) fn order_phones(&self, order: Order) {
        let after_act = matches!(order, Order::Answer { .. });
        let (phone, told) = match order {
            Order::Answer {
                phone,
                number,
                came,
            } => (phone, ToPhone::Done { number, came }),
            Order::News(phone, news) => (phone, ToPhone::News(news)),
        };
        // It is to have what that is about.
        self.tell_news(phone, after_act);
        self.tell_phone(phone, vec![told]);
    }

    fn tell_phone(&self, phone: Key, told: Vec<ToPhone>) {
        self.with_phones(|of| {
            for told in told {
                // Nobody takes it in any more as the app ends.
                let _ = of.orders.send(LineOrder::Tell(phone, told));
            }
        });
    }

    /// Tells the phone what is new by now.
    fn tell_news(&self, phone: Key, after_act: bool) {
        let (now, epoch) = (self.now(), untracked(|| self.epoch.get()));
        let told = self.with_phones(|of| {
            of.paces.entry(phone).or_default().told = Some(now);
            self.peek(|model| of.telling.tell(phone, model, epoch, after_act))
        });
        self.tell_phone(phone, told.unwrap_or_default());
    }

    /// The model changed: the phones that are there are told of it, each in its
    /// time. It is called with every piece of text that streams in.
    pub(super) fn phones_follow(&self) {
        let now = self.now();
        let next = self.with_phones(|of| {
            if of.telling.is_idle() || of.looks_at.is_some_and(|at| at <= now) {
                return None;
            }
            let next = self.peek(|model| {
                let there = model.phones.there.iter();
                let next = there.filter_map(|(key, there)| {
                    let pace = of.paces.get(key)?;
                    Some(pace.next(there.in_front))
                });
                next.min()
            });
            let next = next?.max(now);
            let is_sooner = of.looks_at.is_none_or(|at| next < at);
            is_sooner.then(|| {
                of.looks_at = Some(next);
                next
            })
        });
        let Some(next) = next.flatten() else {
            return;
        };
        let store = *self;
        let wait = Duration::from_millis((next - now).unsigned_abs());
        self.owner
            .run(|| set_timeout(wait, move || store.look_for_phones(next)));
    }

    /// Tells those phones whose time it is. What is new for the others is looked
    /// for in their own.
    fn look_for_phones(&self, at: Millis) {
        let due = self.with_phones(|of| {
            // A sooner one took its place.
            of.looks_at.take_if(|next| *next == at)?;
            Some(self.peek(|model| {
                let there = model.phones.there.iter();
                let due = there.map(|(key, there)| {
                    let pace = of.paces.get(key);
                    (*key, pace.is_none_or(|of| of.next(there.in_front) <= at))
                });
                due.collect::<Vec<_>>()
            }))
        });
        let due = due.flatten().unwrap_or_default();
        let is_all = due.iter().all(|(_, is_due)| *is_due);
        for (phone, _) in due.into_iter().filter(|(_, is_due)| *is_due) {
            self.tell_news(phone, false);
        }
        if !is_all {
            self.phones_follow();
        }
    }

    // What they ask for.

    fn give(&self, number: u64, what: Result<Vec<u8>, String>) {
        self.with_phones(|of| {
            let _ = of.orders.send(LineOrder::Give(number, what));
        });
    }

    /// Answers with what `reads` finds, off the UI's thread.
    fn give_read(
        &self,
        number: u64,
        reads: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let read = blocking(reads).await;
                store.give(number, read.unwrap_or_else(|error| Err(error.to_string())));
            });
        });
    }

    /// Looks up what a phone asked for under this number.
    fn fetch(&self, phone: Key, number: u64, want: Want) {
        let folder_of =
            |project| self.peek(|model| Some(model.project(ProjectId(project))?.folder.clone()));
        match want {
            Want::Entry { thread, entry } => {
                let epoch = untracked(|| self.epoch.get());
                let entry = self.peek(|model| {
                    let conversation = &model.threads.get(&ThreadId(thread))?.conversation;
                    Some(Entry::of(conversation.get(EntryId(entry))?, epoch))
                });
                match entry {
                    Some(entry) => self.give_read(number, move || json(&entry)),
                    None => self.give(number, Err(GONE.to_owned())),
                }
            }
            Want::Picture {
                thread,
                entry,
                address,
                most,
            } => {
                let there = |model: &Model| model.phones.there.get(&phone).cloned();
                let is_direct = self.peek(there).is_some_and(|there| there.way.direct);
                let most_bytes = if is_direct { MOST_BYTES } else { MOST_RELAYED };
                let most = most.clamp(1, MOST_PIXELS);
                self.give_picture(
                    number,
                    (ThreadId(thread), EntryId(entry), address.into()),
                    (most, most_bytes),
                );
            }
            Want::Folders { typed } => {
                self.give_read(number, move || json(&folders::find(&typed)));
            }
            Want::Names { project, typed } => match folder_of(project) {
                Some(folder) => self.give_names(number, folder, typed),
                None => self.give(number, Err(GONE.to_owned())),
            },
        }
    }

    /// Answers with a picture of a text, no larger than `most` in pixels and
    /// bytes.
    fn give_picture(
        &self,
        number: u64,
        (thread, entry, address): (ThreadId, EntryId, SharedString),
        most: (u32, usize),
    ) {
        let Some(picture) = self.picture_now(thread, entry, address.clone()) else {
            return self.give(number, Err(GONE.to_owned()));
        };
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let file = match picture.await {
                    Picture::Shown { file, .. } => file,
                    Picture::Missing(why) => {
                        return store.give(number, Err(why.to_string()));
                    }
                    Picture::Looking => return store.give(number, Err(GONE.to_owned())),
                };
                let small = blocking(move || {
                    pictures::small::small(Path::new(file.as_str()), most.0, most.1)
                });
                let small = small.await.unwrap_or_else(|error| Err(error.to_string()));
                if small.is_err() {
                    // Its beginning is one, so it was not whole yet.
                    store.picture_broke(thread, entry, &address);
                }
                store.give(number, small.map(|small| small.bytes));
            });
        });
    }

    /// The names that fit are looked for in what is known of the folder, for as
    /// long as somebody types: listing it takes `git` a while.
    fn give_names(&self, number: u64, folder: SharedString, typed: String) {
        let store = *self;
        let now = self.now();
        let known = self.with_phones(|of| {
            let is = |(of, at, _): &&(SharedString, Millis, Arc<Names>)| {
                *of == folder && now - at < NAMES_KEEP
            };
            of.names
                .as_ref()
                .filter(is)
                .map(|(.., names)| names.clone())
        });
        let known = known.flatten();
        self.owner.run(|| {
            spawn(async move {
                let at = folder.clone();
                let found = blocking(move || {
                    let names = known.unwrap_or_else(|| {
                        let folder = Path::new(at.as_str());
                        // Without git nothing is known to have changed.
                        let touched = git::touched(folder).unwrap_or_default();
                        Arc::new(Names::list(folder).with(&touched, folder))
                    });
                    let paths = names.find(&typed).into_iter().map(|hit| {
                        let end = if hit.name.is_folder { "/" } else { "" };
                        format!("{}{end}", hit.name.path)
                    });
                    (json(&paths.collect::<Vec<_>>()), names)
                });
                let found = match found.await {
                    Ok((found, names)) => {
                        store.with_phones(|of| {
                            let is_new =
                                |(.., known): &(_, _, Arc<Names>)| !Arc::ptr_eq(known, &names);
                            if of.names.as_ref().is_none_or(is_new) {
                                of.names = Some((folder, now, names));
                            }
                        });
                        found
                    }
                    Err(error) => Err(error.to_string()),
                };
                store.give(number, found);
            });
        });
    }
}

fn json(of: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    serde_json::to_vec(of).map_err(|error| error.to_string())
}

/// What only who sees the code is to have; none where the system has no
/// randomness, and then no code either.
fn secret() -> Option<Secret> {
    let mut secret = [0; 16];
    getrandom::fill(&mut secret)
        .inspect_err(|error| log::error!("618code: no code can be made: {error}"))
        .ok()?;
    Some(Secret(secret))
}

/// Deletes the files of phones that nothing needs any more.
fn tidy(folder: &Path) {
    // There is none before a phone sent one.
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    let now = SystemTime::now();
    for file in files.flatten() {
        let changed = file.metadata().and_then(|of| of.modified());
        let age = changed.ok().and_then(|at| now.duration_since(at).ok());
        if age.is_some_and(|age| age > FILES_KEEP)
            && let Err(error) = std::fs::remove_file(file.path())
        {
            log::warn!("618code: a file from a phone stays: {error}");
        }
    }
}
