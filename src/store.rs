//! The app's store: the only writer of the [`Model`], who tells what reads
//! it of a change, and what carries out the effects an update asks for. The
//! simulated agents are behind it ([`crate::agent`]).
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
//! One loop asks the simulator for what is due, at most once a frame and
//! for all threads together, and dispatches it as one message. It sleeps
//! until the next report, and ends while no agent works: an app at rest
//! only tells the time, once a second. Whatever gives an agent something to
//! do starts it again ([`Store::wake`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_base::DockArea;
use nsh_base::dock::DockAreaApi;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use crate::agent::Millis;
use crate::model::conversation::{Entry, EntryKind};
use crate::model::keybinds::Action;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::windows::Message as WindowMessage;
use crate::model::{Effect, EntryId, Message, Model, Reach, ThreadId, WindowId, input};
use crate::simulator::Simulator;
use crate::{format, model, storage, theme};

/// The least time between two changes by the agents: a frame at 60 a
/// second. A timer and not the display's frames, which stop while the
/// window they are asked of is out of sight, though another shows a thread.
const FRAME: Duration = Duration::from_micros(16_667);
/// How often the times on screen go on.
const CLOCK_TICK: Duration = Duration::from_secs(1);
/// How long the line of the pane in use stays bright.
const PANE_LIT: Duration = Duration::from_secs(2);
/// How long after a key a pane that comes under the pointer was brought
/// there by the key.
const PANES_SETTLE: Duration = Duration::from_millis(250);
/// How long a change waits to be saved: a drag makes many of them.
const SAVE_DELAY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
pub(crate) struct Store {
    model: Stored<Rc<RefCell<Model>>>,
    /// Counts the changes of the model: what every select follows.
    changes: Signal<u64>,
    /// Counts the changes of each entry someone reads.
    entries: Stored<HashMap<(ThreadId, EntryId), Signal<u32>>>,
    agents: Stored<Simulator>,
    /// The loop that asks the agents, by its number: an earlier one ends.
    pump: Stored<u64>,
    began: Instant,
    /// The time, once a second.
    clock: Signal<Millis>,
    windows: Stored<HashMap<WindowId, Handles>>,
    /// The body of each tab, in the window it is open in.
    panes: Stored<HashMap<(WindowId, Kind), ElementRef>>,
    composers: Stored<HashMap<ThreadId, Composer>>,
    /// What is to be saved once the changes settle, and when.
    unsaved: Stored<Unsaved>,
    /// The app is closing: what its windows still tell changes nothing.
    closing: Stored<bool>,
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
}

/// What the store reaches of a thread's composer.
#[derive(Clone, Copy)]
pub(crate) struct Composer {
    pub(crate) field: ElementRef,
    /// The user writes in it: it has the keyboard, and nothing was sent
    /// since it was given that or typed in.
    pub(crate) written: Signal<bool>,
}

#[derive(Default)]
struct Unsaved {
    settings: bool,
    layout: bool,
    /// Counts the changes: only the last one's wait ends in a save.
    changes: u64,
}

/// The store, in the body of any view.
pub(crate) fn store() -> Store {
    use_context::<Store>().expect("the root provides the store")
}

impl Store {
    /// Made once, by the root: restores the settings and the windows, draws
    /// the app in its theme and sets the agents to work.
    pub(crate) fn new() -> Self {
        let settings = storage::load_settings();
        theme::apply(settings.theme);
        let layout = storage::load_layout();
        let store = Self {
            model: stored(Rc::new(RefCell::new(Model::new(
                0,
                settings,
                layout.as_ref(),
            )))),
            changes: signal(0),
            entries: stored(HashMap::new()),
            agents: stored(Simulator::new(0)),
            pump: stored(0),
            began: nsh_core::time::now(),
            clock: signal(0),
            windows: stored(HashMap::new()),
            panes: stored(HashMap::new()),
            composers: stored(HashMap::new()),
            unsaved: stored(Unsaved::default()),
            closing: stored(false),
            owner: Owner::current(),
        };
        set_interval(CLOCK_TICK, move || store.clock.set(store.now()));
        store.wake();
        store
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
    /// app does. It is of the entry at this place now: a reset of the demo
    /// data puts another there ([`Model::resets`]).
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
            let (id, _) = conversation
                .iter()
                .rev()
                .find(|(_, entry)| matches!(entry.kind, EntryKind::Assistant { .. }))?;
            Some((id, model.resets))
        });
        computed(move || {
            if let Some((entry, _)) = written.get() {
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
        nsh_core::time::now()
            .saturating_duration_since(self.began)
            .as_millis() as Millis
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
        let (outcome, touched) = {
            let model = self.model.get();
            let mut model = model.borrow_mut();
            let outcome = model::update(&mut model, now, message);
            let touched = model.take_touched();
            (outcome, touched)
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
    }

    fn carry_out(&self, effects: Vec<Effect>) {
        let mut ordered = false;
        for effect in effects {
            match effect {
                Effect::Order(order) => {
                    let now = self.now();
                    self.agents.with(|agents| agents.order(now, order));
                    ordered = true;
                }
                Effect::Simulate(control) => {
                    let now = self.now();
                    self.agents.with(|agents| agents.control(now, control));
                    ordered = true;
                }
                Effect::FocusWindow(window) => {
                    // One that is made only now takes the keyboard itself.
                    if let Some(window) = self.handles(window).window.get() {
                        window.focus();
                    }
                }
                Effect::FocusPane(window, kind) => self.focus_pane(window, kind),
                Effect::LightPane(window, kind) => self.light_pane(window, kind),
                Effect::ZoomPane(window, pane) => {
                    if let Some(dock) = self.handles(window).dock.api::<DockAreaApi>() {
                        dock.toggle_zoom(pane);
                    }
                }
                Effect::FocusSearch(window) => self.search(window).focus(),
                Effect::FocusComposer(thread) => self.focus_composer(thread),
                Effect::SaveSettings => self.save_soon(|unsaved| unsaved.settings = true),
                Effect::SaveLayout => self.save_soon(|unsaved| unsaved.layout = true),
                Effect::ApplyTheme(id) => theme::apply(id),
            }
        }
        if ordered {
            self.wake();
        }
    }

    // The agents.

    /// Starts the loop that takes in what the agents report, or starts it
    /// over with what is due now.
    pub(crate) fn wake(&self) {
        let store = *self;
        let mine = self.pump.with(|pump| {
            *pump += 1;
            *pump
        });
        self.owner.run(|| {
            spawn(async move {
                while let Some(due) = store.agents.with(|agents| agents.due()) {
                    let wait = Duration::from_millis((due - store.now()).max(0) as u64);
                    timer(wait.max(FRAME)).await;
                    if store.pump.get() != mine {
                        return;
                    }
                    store.collect();
                }
            });
        });
    }

    fn collect(&self) {
        let now = self.now();
        let mut reports = Vec::new();
        self.agents.with(|agents| agents.collect(now, &mut reports));
        if !reports.is_empty() {
            self.dispatch(Message::Agents(reports));
        }
    }

    // The windows, and what is in them.

    fn handles(&self, window: WindowId) -> Handles {
        let owner = self.owner;
        self.windows.with(|windows| {
            *windows.entry(window).or_insert_with(|| {
                owner.run(|| Handles {
                    dock: component_ref(),
                    search: element_ref(),
                    area: stored(Size::default()),
                    window: stored(None),
                    lit: signal(None),
                    lights: stored(0),
                    keyed: stored(None),
                })
            })
        })
    }

    /// The window is open: `opened` reaches it.
    pub(crate) fn opened(&self, window: WindowId, opened: WindowRef) {
        self.handles(window).window.replace(Some(opened));
    }

    /// The handle of the window's dock area.
    pub(crate) fn dock(&self, window: WindowId) -> ComponentRef<DockArea> {
        self.handles(window).dock
    }

    /// The handle of the search field of the window's top bar.
    pub(crate) fn search(&self, window: WindowId) -> ElementRef {
        self.handles(window).search
    }

    /// The handle of the body of a tab.
    pub(crate) fn pane(&self, window: WindowId, kind: Kind) -> ElementRef {
        let owner = self.owner;
        self.panes.with(|panes| {
            *panes
                .entry((window, kind))
                .or_insert_with(|| owner.run(element_ref))
        })
    }

    /// The handle of the thread's composer.
    pub(crate) fn composer(&self, thread: ThreadId) -> Composer {
        let owner = self.owner;
        self.composers.with(|composers| {
            *composers.entry(thread).or_insert_with(|| {
                owner.run(|| Composer {
                    field: element_ref(),
                    written: signal(false),
                })
            })
        })
    }

    /// The window's workspace was laid out as large as `area`.
    pub(crate) fn laid_out(&self, window: WindowId, area: Size<Points>) {
        self.handles(window).area.replace(area);
    }

    /// How large the window's workspace is.
    pub(crate) fn area(&self, window: WindowId) -> Size<Points> {
        self.handles(window).area.get()
    }

    /// A key of `action` was pressed in the window.
    pub(crate) fn press(&self, window: WindowId, action: Action) {
        let handles = self.handles(window);
        handles.keyed.replace(Some(nsh_core::time::now()));
        let area = handles.area.get();
        self.dispatch(Message::Key {
            window,
            action,
            area,
        });
    }

    /// `pick` was picked from the list a key opened over the window, or the
    /// list was closed.
    pub(crate) fn pick(&self, window: WindowId, pick: Option<input::Pick>) {
        let handles = self.handles(window);
        handles.keyed.replace(Some(nsh_core::time::now()));
        let area = handles.area.get();
        self.dispatch(Message::Picked { pick, area });
    }

    /// The tab whose pane has a bright line in the window.
    pub(crate) fn pane_lit(&self, window: WindowId) -> ReadSignal<Option<Kind>> {
        self.handles(window).lit.read_only()
    }

    fn light_pane(&self, window: WindowId, kind: Kind) {
        let Handles { lit, lights, .. } = self.handles(window);
        let light = lights.with(|lights| {
            *lights += 1;
            *lights
        });
        lit.set(Some(kind));
        set_timeout(PANE_LIT, move || {
            if lights.get() == light {
                lit.set(None);
            }
        });
    }

    /// The pointer came over the pane that shows the tab: it gets the
    /// focus, so that the keys work the pane that is pointed at. Not a pane
    /// that a key put under a pointer at rest.
    pub(crate) fn pane_hovered(&self, window: WindowId, kind: Kind) {
        let keyed = self.handles(window).keyed.get();
        let now = nsh_core::time::now();
        if keyed.is_some_and(|at| now.saturating_duration_since(at) < PANES_SETTLE) {
            return;
        }
        self.dispatch(Message::Windows(WindowMessage::Tabs(
            window,
            TabMessage::Focus(kind),
        )));
    }

    /// Gives the window's focused pane the keyboard: Enter or Escape in the
    /// search.
    pub(crate) fn leave_search(&self, window: WindowId) {
        if let Some(kind) = self.peek(|model| model::select::focused(model, window)) {
            self.owner.run(|| self.focus_pane(window, kind));
        }
    }

    /// Gives the pane that shows the tab the keyboard, on the next frame:
    /// the pane may be made in this one, and the list it was picked from
    /// gives the keyboard back as it closes.
    fn focus_pane(&self, window: WindowId, kind: Kind) {
        let store = *self;
        request_animation_frame(move |_| {
            let shown = store.peek(|model| {
                model
                    .windows
                    .get(window)
                    .is_some_and(|window| window.tabs.shows(kind))
            });
            if !shown {
                return;
            }
            // Where the workspace shows one pane at a time, that one.
            if let Some(dock) = store.dock(window).api::<DockAreaApi>() {
                dock.select_panel(kind.panel());
            }
            store.pane(window, kind).focus();
        });
    }

    /// Opens the thread's composer and gives it the keyboard.
    pub(crate) fn focus_composer(&self, thread: ThreadId) {
        let store = *self;
        request_animation_frame(move |_| {
            let Composer { field, written } = store.composer(thread);
            written.set(true);
            field.focus();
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
            unsaved.changes
        });
        set_timeout(SAVE_DELAY, move || {
            if store.unsaved.with(|unsaved| unsaved.changes) == mine {
                store.save();
            }
        });
    }

    fn save(&self) {
        let Unsaved {
            settings, layout, ..
        } = self.unsaved.replace(Unsaved::default());
        self.peek(|model| {
            if settings {
                storage::save_settings(&model.settings);
            }
            if layout {
                storage::save_layout(&model.windows.saved());
            }
        });
    }

    /// The main window is about to close, and the app with it: what waits
    /// to be saved is, before the other windows go and give their tabs up.
    pub(crate) fn close(&self) {
        if !self.closing.replace(true) {
            self.save();
            nsh_core::element::desktop::quit();
        }
    }

    /// An extra window was closed.
    pub(crate) fn closed(&self, window: WindowId) {
        if !self.closing.get() {
            self.dispatch(Message::Windows(WindowMessage::Closed(window)));
        }
    }
}
