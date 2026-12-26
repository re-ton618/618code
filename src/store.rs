//! The app's store: the only writer of the [`Model`], who tells what reads
//! it of a change, and what carries out the effects an update asks for. The
//! agents are behind it ([`crate::agents`]).
//!
//! # Reading
//!
//! - [`Store::select`]: anything of the model but the entries' texts;
//! - [`Store::entry`]: an entry, as its text streams in too;
//! - [`Store::peek`]: once, in an answer to a press.
//!
//! Views never change the model: they [`Store::dispatch`] a [`Message`].
//!
//! # The agents' reports
//!
//! The agents' processes are heard on threads of their own. One loop takes
//! in what they said, at most once a frame and for all threads together,
//! and dispatches it as one message. What is too much for a frame waits for
//! the next ones, in its order. It sleeps while none says anything: an
//! app at rest only tells the time, once a second, and asks for the limits
//! again as one of them starts over. While they are used it asks every few
//! minutes.

mod aside;
mod attach;
mod background;
mod calls;
mod capri;
mod commands;
mod computer;
mod editors;
mod field;
mod folders;
mod hints;
mod last_turn;
pub(crate) mod news;
mod offers;
mod phones;
mod pictures;
mod search;
mod skills;
mod terminals;
mod titles;
mod updates;
mod usage;
mod voice;
mod voice_engines;
mod windows;

pub(crate) use pictures::Picture;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use nsh_base::DockArea;
use nsh_base::dock::DockAreaApi;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::agent::{Agent, Millis, Order, Report};
use crate::agents::{Agents, Heard, Reached};
use crate::clock::Moment;
use crate::editors::Editors;
use crate::instance::Calls;
use crate::model::conversation::{Entry, EntryKind};
use crate::model::folders::Part;
use crate::model::projects::{Message as ProjectMessage, Purpose};
use crate::model::steering::Way;
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::unkept::Message as UnkeptMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Effect, EntryId, Message, Model, ProjectId, Reach, ThreadId, WindowId};
use crate::remote::link::Carrier;
use crate::search::Library;
use crate::ui::Popup;
use crate::{Computer, format, model, storage, theme};

/// The least time between two changes by the agents: a frame at 60 a
/// second. A timer and not the display's frames, which stop while the
/// window they are asked of is out of sight, though another shows a thread.
const FRAME: Duration = Duration::from_micros(16_667);
/// How long at the most what the agents said is taken in for at once, however
/// much there is: half a frame, as what came of it is still to be drawn.
const HEARS: Duration = Duration::from_millis(8);
/// How often the times on screen go on.
const CLOCK_TICK: Duration = Duration::from_secs(1);
/// How far the system's clock goes from the app's own before it is taken to
/// be set anew, in milliseconds.
const CLOCK_STEP: Millis = 1_000;
/// How long the line of the pane in use stays bright.
const PANE_LIT: Duration = Duration::from_secs(2);
/// How long after a key a pane that comes under the pointer was brought
/// there by the key.
const PANES_SETTLE: Duration = Duration::from_millis(250);
/// How long a change waits to be saved: a drag makes many of them.
const SAVE_DELAY: Duration = Duration::from_millis(400);
/// How long one waits at the most, while others go on to come: the app may
/// be ended at any time.
const SAVE_BY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(crate) struct Store {
    model: Stored<Rc<RefCell<Model>>>,
    /// Counts the changes of the model: what every select follows.
    changes: Signal<u64>,
    /// Counts the changes of each entry someone reads.
    entries: Stored<HashMap<(ThreadId, EntryId), Signal<u32>>>,
    agents: Stored<Agents>,
    voice: voice::Voice,
    capri: Stored<crate::omp::capri::Capri>,
    reached: Stored<Reached>,
    editors: Stored<Arc<dyn Editors>>,
    /// When the providers' limits were last asked for, and whether that is
    /// not answered yet.
    usage_asked: Stored<Option<Instant>>,
    /// What the agents used, as far as it was read.
    books: Stored<usage::Books>,
    usage_awaited: Stored<bool>,
    /// When each part of a project's folder was last looked at.
    looked: Stored<HashMap<(ProjectId, Part), Instant>>,
    branches: Stored<folders::Branches>,
    wakefulness: Stored<background::Wakefulness>,
    telling: Stored<news::Telling>,
    /// Whether the last download of a speech engine still goes on.
    downloads: Stored<Arc<AtomicBool>>,
    began: Moment,
    /// When that was, in milliseconds of the system's clock as it is set
    /// now.
    epoch: Signal<Millis>,
    /// The time, once a second.
    clock: Signal<Millis>,
    windows: Stored<HashMap<WindowId, Handles>>,
    /// The body of each tab, in the window it is open in.
    panes: Stored<HashMap<(WindowId, Kind), Pane>>,
    composers: Stored<HashMap<ThreadId, Composer>>,
    /// The shells, and what is on their screens.
    terminals: Stored<terminals::Terminals>,
    written: terminals::Written,
    /// What is to be saved once the changes settle, and when.
    unsaved: Stored<Unsaved>,
    /// The conversations of all threads, for what is looked for in them, and
    /// for each window what gives up what it looks for now.
    library: Stored<Arc<Library>>,
    looks: Stored<HashMap<WindowId, Arc<AtomicBool>>>,
    /// The fields of the strips that find words in a thread.
    finds: Stored<HashMap<ThreadId, ElementRef>>,
    /// The pictures in what the agents say, as far as they were looked for.
    pictures: Stored<pictures::Pictures>,
    /// The app is closing: what its windows still tell changes nothing.
    closing: Stored<bool>,
    /// Where the folders are noted for what the threads' last turns change;
    /// none where the system gives the app no folder.
    noted_in: Stored<Option<PathBuf>>,
    /// What runs the line to the user's phones, or to the computer.
    carrier: Stored<Arc<dyn Carrier>>,
    /// The line to the computer, on a phone, and whether it is to stay while the
    /// app is in the background.
    reached_by: Stored<computer::Reached>,
    keeps_in_touch: Signal<bool>,
    /// The line to the phones, on the computer.
    phones: Stored<Option<phones::Phones>>,
    /// The newer release of the app that was found.
    offer: Stored<updates::Offer>,
    /// The root's owner, which the store was made under: what its effects
    /// start lives as long as it does.
    owner: Owner,
}

/// What the store reaches of a window.
#[derive(Clone, Copy)]
struct Handles {
    dock: ComponentRef<DockArea>,
    /// The search field of its top bar.
    search: ElementRef,
    /// How large its workspace is laid out.
    area: Stored<Size<Points>>,
    window: Stored<Option<WindowRef>>,
    /// The tab whose pane a key just worked, whose line is bright, and how
    /// many times one was made so: only the last goes out again.
    lit: Signal<Option<Kind>>,
    lights: Stored<u64>,
    /// When a key last worked the workspace.
    keyed: Stored<Option<Instant>>,
    /// Something in it has the keyboard.
    has_keyboard: Stored<bool>,
    /// The field that had the keyboard last, until a pane took it.
    typed: Stored<Option<Typed>>,
    /// It has it still, and not only had it.
    types: Stored<bool>,
    /// The search, where it has it or had it after that field.
    searched: Stored<Option<Typed>>,
}

/// A field that one types in, and the tab it is in.
#[derive(Clone, Copy)]
pub(crate) struct Typed {
    /// None for the search, which is over all tabs.
    pub(crate) tab: Option<Kind>,
    pub(crate) field: ElementRef,
    /// What is in it, where it shows that otherwise once it is left.
    pub(crate) text: Option<Signal<String>>,
    /// Where the caret is, once that was told.
    pub(crate) caret: Stored<Option<u32>>,
    /// The text and the caret as it was left.
    pub(crate) left: Stored<Option<(String, u32)>>,
}

impl PartialEq for Typed {
    fn eq(&self, other: &Self) -> bool {
        self.tab == other.tab && self.field.node() == other.field.node()
    }
}

/// What the store reaches of a tab, and what that is made under.
struct Pane {
    owner: Owner,
    body: ElementRef,
}

/// What the store reaches of a thread's composer.
#[derive(Clone, Copy)]
pub(crate) struct Composer {
    pub(crate) field: ElementRef,
    /// The user is in it: it has the keyboard, until it is left or the
    /// cell that sends is pressed.
    pub(crate) written: Signal<bool>,
    /// The panel of the model, over its cell.
    pub(crate) setup: Popup,
    /// A command opened that, for this: it closes on a choice.
    pub(crate) commanded: Stored<Option<model::commands::Choice>>,
    /// The menu of what the agent may do, over its cell, is up.
    pub(crate) permissions: Signal<bool>,
}

#[derive(Default)]
struct Unsaved {
    settings: bool,
    layout: bool,
    work: bool,
    talk: bool,
    phones: bool,
    /// Counts the changes: only the last one's wait ends in a save, or one
    /// that is over late.
    changes: u64,
    /// When the first of them came.
    since: Option<Instant>,
}

/// The store, in the body of any view.
pub(crate) fn store() -> Store {
    use_context::<Store>().expect("the root provides the store")
}

impl Store {
    /// Made once, by the root: draws the app of `model` in its theme, asks
    /// the agents, which are `reached` so, what they offer, and looks what
    /// there is on this `computer`. `calls` are what is asked from outside the
    /// app. It started at `epoch`, by which `model` counts its times too.
    pub(crate) fn new(
        model: Model,
        epoch: Millis,
        reached: Reached,
        computer: Computer,
        calls: Calls,
    ) -> Self {
        let Computer {
            editors,
            shells,
            awake,
            places,
            carrier,
        } = computer;
        theme::apply(model.settings.theme);
        let (heard, hears) = unbounded_channel();
        let of_the_app = reached.of(Agent::OF_THE_APP);
        let (voice, hears_voice) = voice::Voice::new(of_the_app.clone());
        let (capri, hears_capri) = capri::new(of_the_app.clone());
        let (terminals, wrote) = terminals::Terminals::new(shells);
        let library = search::library(&reached);
        let (telling, told) = news::new();
        let (branches, hears_branches) = folders::Branches::new();
        let store = Self {
            model: stored(Rc::new(RefCell::new(model))),
            changes: signal(0),
            entries: stored(HashMap::new()),
            agents: stored(Agents::new(&reached, &heard, epoch)),
            voice,
            capri,
            reached: stored(reached),
            editors: stored(editors),
            usage_asked: stored(None),
            books: stored(usage::Books::new(places)),
            usage_awaited: stored(false),
            looked: stored(HashMap::new()),
            branches: stored(branches),
            wakefulness: stored(background::Wakefulness::new(awake)),
            telling,
            downloads: stored(Arc::default()),
            began: Moment::now(),
            epoch: signal(epoch),
            clock: signal(0),
            windows: stored(HashMap::new()),
            panes: stored(HashMap::new()),
            composers: stored(HashMap::new()),
            terminals: stored(terminals),
            written: signal(BTreeMap::new()),
            unsaved: stored(Unsaved::default()),
            library: stored(library),
            looks: stored(HashMap::new()),
            finds: stored(HashMap::new()),
            pictures: stored(pictures::Pictures::new(epoch)),
            closing: stored(false),
            noted_in: stored(data_dir().map(|folder| folder.join("turns"))),
            carrier: stored(carrier),
            reached_by: stored(computer::Reached::default()),
            keeps_in_touch: signal(false),
            phones: stored(None),
            offer: stored(updates::Offer::default()),
            owner: Owner::current(),
        };
        store.run_news(told);
        if store.is_a_phones() {
            store.run_on_a_phone();
            return store;
        }
        set_interval(CLOCK_TICK, move || {
            store.read_clock();
            store.report(|agents, now, reports| agents.tidy(now, reports));
            store.renew_usage();
            store.renew_ledger();
            store.tidy_voice();
            store.tidy_capri();
            store.look_at_terminals();
            store.end_snoozes();
            store.renew_code();
            store.renew_release();
        });
        spawn(store.hear(hears));
        spawn(store.hear_branches(hears_branches));
        store.run_voice(hears_voice);
        store.run_capri(hears_capri);
        store.run_terminals(wrote);
        store.run_background();
        store.run_calls(calls);
        store.run_phones(&*store.carrier.get());
        for agent in Agent::ALL {
            store.ask_offers(agent);
        }
        store.ask_usage();
        store.read_branches();
        store.find_editors();
        store.find_engines();
        store.tidy_turns();
        store.tidy_pictures();
        store
    }

    /// Now, in milliseconds of the system's clock: when the app starts, as
    /// it is called then. What is to be at a time of day goes by it.
    pub(crate) fn epoch() -> Millis {
        nsh_core::time::unix_ms() as Millis
    }

    /// The time goes on. Where the system's clock was set anew, times of day
    /// are by that from here on.
    fn read_clock(&self) {
        let now = self.now();
        let epoch = Self::epoch() - now;
        let by = epoch - untracked(|| self.epoch.get());
        if by.abs() >= CLOCK_STEP {
            self.epoch.set(epoch);
            self.agents.with(|agents| agents.clock_set(epoch));
            self.dispatch(Message::ClockSet(by));
            if by.abs() >= model::computer::CLOCKS_DIFFER {
                self.tell_phones_the_clock();
            }
        }
        self.clock.set(now);
    }

    // Reading.

    /// A derived value of the model; its readers run again only when it
    /// changes. It does not follow a text that streams in ([`Self::entry`]).
    pub(crate) fn select<T: PartialEq + 'static>(
        &self,
        read: impl Fn(&Model) -> T + 'static,
    ) -> Memo<T> {
        let store = *self;
        computed(move || {
            store.changes.get();
            store.peek(&read)
        })
    }

    /// Something of an entry, which follows its text as it streams in: its
    /// readers run again only when this changes, and nothing else in the
    /// app does.
    pub(crate) fn entry<T: PartialEq + Default + 'static>(
        &self,
        thread: ThreadId,
        id: EntryId,
        read: impl Fn(&Entry) -> T + 'static,
    ) -> Memo<T> {
        let store = *self;
        let revision = self.revision(thread, id);
        computed(move || {
            revision.get();
            store
                .peek(|model| {
                    let thread = model.threads.get(&thread)?;
                    thread.conversation.get(id).map(&read)
                })
                .unwrap_or_default()
        })
    }

    /// The last line the thread's agent wrote, as it writes it.
    pub(crate) fn last_line(&self, thread: ThreadId) -> Memo<SharedString> {
        let store = *self;
        let written = self.select(move |model| {
            let conversation = &model.threads.get(&thread)?.conversation;
            let mut entries = conversation.iter().rev();
            let (id, _) =
                entries.find(|(_, entry)| matches!(entry.kind, EntryKind::Assistant { .. }))?;
            Some(id)
        });
        let told = self.select(move |model| model::computer::says(model, thread));
        computed(move || {
            if let Some(told) = told.get() {
                return told;
            }
            if let Some(entry) = written.get() {
                store.revision(thread, entry).get();
            }
            store.peek(|model| model::select::last_line(model, thread))
        })
    }

    /// Something of the model as it is now, read once: nothing is kept to
    /// follow it.
    pub(crate) fn peek<T>(&self, read: impl FnOnce(&Model) -> T) -> T {
        read(&self.model.get().borrow())
    }

    /// Now, for what a press needs of it. What shows a time follows
    /// [`Self::elapsed`] or [`Self::ago`].
    pub(crate) fn now(&self) -> Millis {
        self.began.elapsed().as_millis() as Millis
    }

    /// The time, which goes on once a second.
    pub(crate) fn clock(&self) -> ReadSignal<Millis> {
        self.clock.read_only()
    }

    /// How long it is since `since`, as it goes on; empty for none.
    pub(crate) fn elapsed(
        &self,
        since: impl Fn() -> Option<Millis> + 'static,
    ) -> Memo<SharedString> {
        let clock = self.clock;
        computed(move || {
            since()
                .map(|since| format::elapsed(clock.get() - since))
                .unwrap_or_default()
        })
    }

    /// Roughly how long ago `at` was.
    pub(crate) fn ago(&self, at: impl Fn() -> Millis + 'static) -> Memo<SharedString> {
        let clock = self.clock;
        computed(move || format::ago(clock.get() - at()))
    }

    /// The day and the time of day it was at `at`.
    pub(crate) fn date(&self, at: Millis) -> SharedString {
        format::date(self.epoch.get() + at)
    }

    /// From when to when it was, or since when it goes on.
    pub(crate) fn span(&self, from: Millis, to: Option<Millis>) -> SharedString {
        let of = |at| self.epoch.get() + at;
        format::span(of(from), to.map(of), of(self.now()))
    }

    /// The time of day it was at `at`, with the day where that is not today.
    pub(crate) fn moment(&self, at: impl Fn() -> Millis + 'static) -> Memo<SharedString> {
        let Self { clock, epoch, .. } = *self;
        computed(move || format::moment(epoch.get() + at(), epoch.get() + clock.get()))
    }

    /// How long the thread runs, to the second, or roughly how long ago it
    /// last had something to show.
    pub(crate) fn time_of(&self, thread: ThreadId) -> Memo<SharedString> {
        let since = self.select(move |model| model::select::since(model, thread));
        let clock = self.clock;
        computed(move || match since.get() {
            Some((at, true)) => format::elapsed(clock.get() - at),
            Some((at, false)) => format::ago(clock.get() - at),
            None => SharedString::default(),
        })
    }

    /// Counts the changes of an entry, once someone reads it.
    fn revision(&self, thread: ThreadId, id: EntryId) -> Signal<u32> {
        let owner = self.owner;
        self.entries.with(|entries| {
            *entries
                .entry((thread, id))
                .or_insert_with(|| owner.run(|| signal(0)))
        })
    }

    // Writing.

    /// Changes the model by `message`, tells what reads what it changed, and
    /// carries out what it asks for.
    pub(crate) fn dispatch(&self, message: Message) {
        let now = self.now();
        let (outcome, touched, pictured) = {
            let model = self.model.get();
            let mut model = model.borrow_mut();
            let outcome = model::update(&mut model, now, message);
            let touched = model.take_touched();
            let pictured = model.take_pictured();
            (outcome, touched, pictured)
        };
        batch(|| {
            for entry in touched {
                let read = self.entries.with(|entries| entries.get(&entry).copied());
                if let Some(revision) = read {
                    revision.update(|count| *count += 1);
                }
            }
            if outcome.reach == Reach::Model {
                self.changes.update(|count| *count += 1);
            }
        });
        // A task ends with the owner it was started under, and a press is
        // handled under its view's: what an effect starts is the store's,
        // so it outlives the view that asked.
        self.owner.run(|| self.carry_out(outcome.effects));
        self.keep_pictures(pictured);
        if outcome.reach != Reach::Nothing {
            self.phones_follow();
        }
    }

    fn carry_out(&self, mut effects: Vec<Effect>) {
        if self.is_a_phones() {
            effects = self.on_a_phone(effects);
        }
        for effect in effects {
            match effect {
                Effect::Order(order) => self.order(order),
                Effect::WriteTitle(thread) => self.write_title(thread),
                Effect::GoOnAfter(thread, wait) => self.go_on_after(thread, wait),
                Effect::ChooseFolder(purpose) => self.choose_folder(purpose),
                Effect::ReadBranches => self.read_branches(),
                Effect::LookAtFolder(project, parts) => {
                    for part in parts {
                        self.look_at_folder(project, part);
                    }
                }
                Effect::ListFolder(project, path) => self.list_folder(project, path),
                Effect::ReadFile(file) => self.read_file(file),
                Effect::ListNames(project, again) => self.list_names(project, again),
                Effect::FindNames => self.find_names(),
                Effect::CheckPath(thread, path) => self.check_path(thread, path),
                Effect::Write(thread, written) => self.write(thread, written),
                Effect::AskUsage => self.ask_usage(),
                Effect::VoiceEngines(task) => self.voice_engines(task),
                Effect::OpenIn(editor, path) => self.open_in(editor, path),
                Effect::FocusWindow(window) => {
                    // One that is made only now takes the keyboard itself.
                    if let Some(window) = self.handles(window).window.get() {
                        window.focus();
                    }
                }
                Effect::FocusPane(window, kind) => self.focus_pane(window, kind),
                Effect::HearKeyUp(window, kind) => self.pane(window, kind).focus(),
                Effect::LightPane(window, kind) => self.light_pane(window, kind),
                Effect::ZoomPane(window, pane) => {
                    if let Some(dock) = self.handles(window).dock.api::<DockAreaApi>() {
                        dock.toggle_zoom(pane);
                    }
                }
                Effect::FocusSearch(window) => self.search(window).focus(),
                Effect::FocusComposer(thread) => self.focus_composer(thread),
                Effect::SendSoon(thread, way) => self.send_soon(thread, way),
                Effect::Voice(order) => self.order_voice(order),
                Effect::Capri(order) => self.order_capri(order),
                Effect::OpenSetup(thread, choice) => {
                    let composer = self.composer(thread);
                    composer.commanded.replace(Some(choice));
                    composer.setup.open();
                }
                Effect::OpenPermissions(thread) => self.composer(thread).permissions.set(true),
                Effect::ChooseFiles(thread) => self.attach(thread),
                Effect::AskCommands(project, agent) => self.ask_commands(project, agent),
                Effect::StartTerminal(id, folder) => self.start_terminal(id, &folder),
                Effect::LookBeforeEnd(id) => self.look_before_end(id),
                Effect::EndTerminal(id) => self.end_terminal(id),
                Effect::LeaveTerminal(window) => self.give_back(window),
                Effect::ReadUsage => self.read_usage(),
                Effect::SaveSettings => self.save_soon(|unsaved| unsaved.settings = true),
                Effect::SaveLayout => self.save_soon(|unsaved| unsaved.layout = true),
                Effect::SaveWork => self.save_soon(|unsaved| unsaved.work = true),
                Effect::ApplyTheme(id) => theme::apply(id),
                Effect::SaveTalk => self.save_soon(|unsaved| unsaved.talk = true),
                Effect::NoteTurn(note) => self.note_turn(note),
                Effect::ForgetTurn(place) => self.forget_turn(&place),
                Effect::Quit => self.quit(),
                Effect::LookForWords(window) => self.look_for_words(window),
                Effect::FocusFind(thread) => self.focus_find(thread),
                Effect::RestFind(thread) => self.rest_find(thread),
                Effect::StartRun(id, folder, command) => self.start_run(id, &folder, &command),
                Effect::TypeRun(id) => self.type_run(id),
                Effect::News(order) => self.order_news(order),
                Effect::Skills(order) => self.order_skills(order),
                Effect::Computer(order) => self.order_computer(order),
                Effect::Phones(order) => self.order_phones(order),
                Effect::SavePhones => self.save_soon(|unsaved| unsaved.phones = true),
                Effect::Updates(order) => self.order_update(order),
            }
        }
    }

    // The agents.

    fn order(&self, order: Order) {
        self.report(|agents, now, reports| agents.order(now, order, reports));
    }

    fn go_on_after(&self, thread: ThreadId, wait: Millis) {
        let store = *self;
        spawn(async move {
            timer(Duration::from_millis(wait.unsigned_abs())).await;
            store.dispatch(Message::Threads(ThreadMessage::GoOn(thread)));
        });
    }

    fn send_soon(&self, thread: ThreadId, way: Way) {
        let store = *self;
        let sent = match way {
            Way::Set => ThreadMessage::Sent(thread),
            Way::Other => ThreadMessage::SentOther(thread),
        };
        spawn(async move {
            timer(Duration::ZERO).await;
            store.dispatch(Message::Threads(sent));
        });
    }

    /// Dispatches what the agents have to say as `of` is done with them.
    fn report(&self, of: impl FnOnce(&mut Agents, Millis, &mut Vec<Report>)) {
        let now = self.now();
        let mut reports = Vec::new();
        self.agents.with(|agents| of(agents, now, &mut reports));
        if !reports.is_empty() {
            self.dispatch(Message::Agents(reports));
        }
    }

    /// Takes in what the agents say for as long as the app is there.
    async fn hear(self, mut hears: UnboundedReceiver<Heard>) {
        while let Some(first) = hears.recv().await {
            self.report(|agents, now, reports| {
                agents.hear(now, first, &mut hears, HEARS, reports);
            });
            timer(FRAME).await;
        }
    }

    // The folders.

    /// Lets the user choose a folder in the system's dialog.
    fn choose_folder(&self, purpose: Purpose) {
        let dialog = file_dialog().title("Choose a folder");
        self.choose(dialog.open_folder(), move |store, chosen| {
            for folder in chosen {
                let chosen = ProjectMessage::Chosen(folder, purpose);
                store.dispatch(Message::Projects(chosen));
            }
        });
    }

    /// Lets the user choose files to go with the thread's next message.
    pub(crate) fn attach(&self, thread: ThreadId) {
        let folder = self.peek(|model| {
            // The folder is on the computer, and the files are the phone's.
            let is_here = model.computer.is_none();
            is_here.then(|| model::select::folder(model, thread))?
        });
        let mut dialog = file_dialog().title("Attach files");
        if let Some(folder) = folder {
            dialog = dialog.directory(folder.to_string());
        }
        self.choose(dialog.open_files(), move |store, chosen| {
            if !chosen.is_empty() {
                let files = chosen.into_iter().map(SharedString::from).collect();
                store.dispatch(Message::Threads(ThreadMessage::Attached(thread, files)));
            }
        });
    }

    /// Gives `then` what the user chose in a dialog, if anything.
    fn choose<P: IntoIterator<Item = PathBuf>>(
        &self,
        chosen: impl Future<Output = Result<P, String>> + 'static,
        then: impl FnOnce(Self, Vec<String>) + 'static,
    ) {
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                match chosen.await {
                    Ok(chosen) => {
                        let paths = chosen
                            .into_iter()
                            .map(|path| path.to_string_lossy().into_owned());
                        then(store, paths.collect());
                    }
                    Err(error) => log::error!("618code: nothing can be chosen: {error}"),
                }
            });
        });
    }

    // Keeping what is to be kept.

    fn save_soon(&self, change: impl FnOnce(&mut Unsaved)) {
        if self.closing.get() {
            return;
        }
        let store = *self;
        let mine = self.unsaved.with(|unsaved| {
            change(unsaved);
            unsaved.changes += 1;
            unsaved.since.get_or_insert_with(nsh_core::time::now);
            unsaved.changes
        });
        set_timeout(SAVE_DELAY, move || {
            let now = nsh_core::time::now();
            let is_time = store.unsaved.with(|unsaved| {
                let late = |since| now.saturating_duration_since(since) >= SAVE_BY;
                unsaved.changes == mine || unsaved.since.is_some_and(late)
            });
            if is_time {
                store.save();
            }
        });
    }

    /// Saves what changed. What is refused is tried again with the next change
    /// of anything, and the user is told.
    fn save(&self) {
        let mut unsaved = self.unsaved.replace(Unsaved::default());
        let epoch = untracked(|| self.epoch.get());
        let mut why = None;
        let mut tries = |is_unsaved: &mut bool, save: &dyn Fn(&Model) -> storage::Kept| {
            if *is_unsaved {
                let kept = self.peek(save);
                *is_unsaved = kept.is_err();
                why = why.take().or(kept.err());
            }
        };
        tries(&mut unsaved.settings, &|model| {
            storage::save_settings(&model.settings)
        });
        tries(&mut unsaved.layout, &|model| {
            storage::save_layout(&model.layout())
        });
        tries(&mut unsaved.work, &|model| {
            storage::save_work(model.work(epoch))
        });
        tries(&mut unsaved.talk, &|model| {
            storage::save_talk(&model.capri.talk, epoch)
        });
        tries(&mut unsaved.phones, &|model| {
            storage::save_phones(&model.phones.paired)
        });
        self.unsaved.with(|of| {
            of.settings = unsaved.settings;
            of.layout = unsaved.layout;
            of.work = unsaved.work;
            of.talk = unsaved.talk;
            of.phones = unsaved.phones;
        });
        self.is_kept(why.map_or(Ok(()), Err));
    }

    /// The user is told of what is not.
    fn is_kept(&self, kept: storage::Kept) {
        if !self.closing.get() {
            self.dispatch(Message::Unkept(UnkeptMessage::Saved(kept.err())));
        }
    }

    /// An extra window was closed.
    pub(crate) fn closed(&self, window: WindowId) {
        if !self.closing.get() {
            self.dispatch(Message::Windows(WindowMessage::Closed(window)));
        }
    }
}
