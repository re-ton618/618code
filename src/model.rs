//! The app's state, free of any UI: [`update`] changes it, and the store
//! ([`crate::store`]) carries out the [`Effect`]s it returns.
//!
//! # What a message reaches
//!
//! There is one [`Model`] and one writer of it. What reads it, though, is
//! told of a change at two grains, as text streams in up to sixty times a
//! second, in several threads at once:
//!
//! - [`Reach::Entries`]: only the text of entries grew. The readers of those
//!   entries run again, and nothing else does: not the sidebar, the bars,
//!   the other entries, nor their selects.
//! - [`Reach::Model`]: anything else. Every select runs again, and what
//!   shows one is drawn again if what it selected differs.
//!
//! The alternative, the texts in signals of their own beside the model,
//! would take them out of `update`, which could then no longer be tested as
//! a function, and would tear a tab's text from the thread it moves with.
//! Which entries changed is not for an update to say, and so not for one to
//! forget: a [`conversation::Conversation`] notes every entry it lends out to be
//! changed, and the store collects the notes ([`Model::take_touched`]).
//!
//! # Where a message goes
//!
//! Each part of the model has a module with its state, its messages and its
//! selects, and one variant of [`Message`] here. What the views keep of
//! their own is in [`chat`], and in [`chrome`] for what is around it.

pub(crate) mod chat;
pub(crate) mod chrome;
pub(crate) mod conversation;
pub(crate) mod input;
pub(crate) mod keybinds;
pub(crate) mod layout_text;
pub(crate) mod select;
pub(crate) mod settings;
pub(crate) mod tabs;
#[cfg(test)]
mod tests;
pub(crate) mod thread;
pub(crate) mod threads;
pub(crate) mod windows;

use std::collections::BTreeMap;

use nsh_core::geometry::{Points, Size};
use nsh_core::prelude::SharedString;

pub(crate) use crate::agent::{Millis, ThreadId};
use crate::agent::{Order, Report, Usage};
use crate::simulator;
pub(crate) use conversation::EntryId;
use settings::Settings;
use tabs::Kind;
pub(crate) use thread::{Desk, Status, Thread};
pub(crate) use windows::WindowId;
use windows::Windows;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ProjectId(pub(crate) u32);

/// A folder the agents work in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Project {
    pub(crate) id: ProjectId,
    pub(crate) name: SharedString,
    /// Where it is, as the user writes it: `~/Work/harbor`.
    pub(crate) folder: SharedString,
    pub(crate) branches: Vec<SharedString>,
}

pub(crate) struct Model {
    pub(crate) projects: Vec<Project>,
    pub(crate) threads: BTreeMap<ThreadId, Thread>,
    /// The number of the next thread. None is given twice: what the views
    /// and the agents keep of a thread that is gone is not another's.
    next_thread: u32,
    /// How often the demo data was reset: the entries of a thread are then
    /// others, though the thread and their places are the same.
    pub(crate) resets: u32,
    /// The threads the user looked at, the last one first.
    pub(crate) recent: Vec<ThreadId>,
    /// What is used up of each provider's limits.
    pub(crate) usage: Vec<Usage>,
    pub(crate) windows: Windows,
    pub(crate) settings: Settings,
    pub(crate) chat: chat::State,
    pub(crate) chrome: chrome::State,
    /// The list of tabs a key opened, and where the one picked goes.
    pub(crate) opening: Option<input::Opening>,
}

/// What the views, the keys and the agents tell the model.
#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Everything the agents reported since the last frame.
    Agents(Vec<Report>),
    Threads(threads::Message),
    Windows(windows::Message),
    Settings(settings::Message),
    Chat(chat::Message),
    Chrome(chrome::Message),
    /// A key of `action` was pressed in a window whose workspace is laid
    /// out as large as `area`.
    Key {
        window: WindowId,
        action: keybinds::Action,
        area: Size<Points>,
    },
    /// A tab was picked from the list a key opened, or the list closed.
    Picked {
        pick: Option<input::Pick>,
        area: Size<Points>,
    },
}

/// What an update asks the store to do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Effect {
    /// Tells the agent of a thread.
    Order(Order),
    /// Tells the simulator what no agent is told.
    Simulate(simulator::Control),
    /// Brings the window to the front.
    FocusWindow(WindowId),
    /// Gives the keyboard to the pane of the window that shows the tab.
    FocusPane(WindowId, Kind),
    /// Makes the line of that pane bright for a moment: a key worked it.
    LightPane(WindowId, Kind),
    /// Lets the tab group of this id fill the window's workspace, or none.
    ZoomPane(WindowId, Option<u64>),
    FocusSearch(WindowId),
    /// Gives the keyboard to the composer of the thread.
    FocusComposer(ThreadId),
    SaveSettings,
    SaveLayout,
    ApplyTheme(crate::theme::Id),
}

/// Who is to hear of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    /// No one: what changed is only read when a view is made.
    Nothing,
    /// The readers of the entries that were touched.
    Entries,
    /// The readers of those, and of the model.
    Model,
}

/// What came of an update.
#[derive(Debug, PartialEq)]
pub(crate) struct Outcome {
    pub(crate) reach: Reach,
    pub(crate) effects: Vec<Effect>,
}

impl From<Vec<Effect>> for Outcome {
    /// An update that changed the model.
    fn from(effects: Vec<Effect>) -> Self {
        Self {
            reach: Reach::Model,
            effects,
        }
    }
}

impl From<Reach> for Outcome {
    fn from(reach: Reach) -> Self {
        Self {
            reach,
            effects: Vec::new(),
        }
    }
}

/// Changes `model` by `message`, which came at `now`.
pub(crate) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let outcome = match message {
        Message::Agents(reports) => threads::reported(model, reports),
        Message::Threads(message) => threads::update(model, now, message),
        Message::Windows(message) => windows::update(model, message),
        Message::Settings(message) => settings::update(model, now, message),
        Message::Chat(message) => chat::update(model, now, message),
        Message::Chrome(message) => chrome::update(model, message),
        Message::Key {
            window,
            action,
            area,
        } => model.key_pressed(now, window, action, area).into(),
        Message::Picked { pick, area } => model.picked(now, pick, area).into(),
    };
    if outcome.reach == Reach::Model {
        model.look_at_focused();
    }
    outcome
}

impl Model {
    /// The demo world, in the windows and with the settings of the last
    /// run, if there was one.
    pub(crate) fn new(
        now: Millis,
        settings: Settings,
        layout: Option<&windows::SavedLayout>,
    ) -> Self {
        let world = simulator::world::demo(now);
        let projects: Vec<Project> = world
            .projects
            .iter()
            .zip(0..)
            .map(|(project, id)| Project {
                id: ProjectId(id),
                name: project.name.into(),
                folder: project.folder.into(),
                branches: project.branches.iter().map(|&name| name.into()).collect(),
            })
            .collect();
        let threads: BTreeMap<_, _> = world
            .threads
            .into_iter()
            .map(|seed| (seed.id, Thread::remembered(seed, &settings.profiles)))
            .collect();
        let mut recent: Vec<ThreadId> = threads.keys().copied().collect();
        recent.sort_by_key(|id| std::cmp::Reverse(threads[id].changed_at));
        let windows = Windows::restored(layout, |thread| threads.contains_key(&thread));
        let mut model = Self {
            projects,
            next_thread: threads.keys().next_back().map_or(1, |id| id.0 + 1),
            threads,
            resets: 0,
            recent,
            usage: world.usage,
            windows,
            settings,
            chat: chat::State::default(),
            chrome: chrome::State::default(),
            opening: None,
        };
        model.take_touched();
        model.look_at_focused();
        model
    }

    pub(crate) fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// What the thread is written to with.
    pub(crate) fn desk(&self, id: ThreadId) -> Option<&Desk> {
        self.threads.get(&id).map(|thread| &thread.desk)
    }

    pub(crate) fn desk_mut(&mut self, id: ThreadId) -> Option<&mut Desk> {
        self.threads.get_mut(&id).map(|thread| &mut thread.desk)
    }

    /// The entries an update touched since this was last asked.
    pub(crate) fn take_touched(&mut self) -> Vec<(ThreadId, EntryId)> {
        let mut touched = Vec::new();
        for (&id, thread) in &mut self.threads {
            touched.extend(thread.conversation.take_touched().map(|entry| (id, entry)));
        }
        touched
    }

    /// The thread in front of the user is looked at: what it finished is
    /// read, and it is the last one used.
    fn look_at_focused(&mut self) {
        let front = self
            .windows
            .focused()
            .and_then(|window| select::focused(self, window));
        let Some(Kind::Thread(id)) = front else {
            return;
        };
        if let Some(thread) = self.threads.get_mut(&id) {
            thread.seen();
        }
        if self.recent.first() != Some(&id) {
            self.recent.retain(|&other| other != id);
            self.recent.insert(0, id);
        }
    }
}
