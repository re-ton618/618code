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

pub(crate) mod aim;
pub(crate) mod aside;
mod at_hand;
pub(crate) mod background;
pub(crate) mod bar;
pub(crate) mod capri;
pub(crate) mod catalog;
pub(crate) mod chat;
pub(crate) mod chrome;
mod clock;
pub(crate) mod commands;
pub(crate) mod computer;
pub(crate) mod context;
pub(crate) mod conversation;
pub(crate) mod editors;
pub(crate) mod field;
pub(crate) mod find;
pub(crate) mod folders;
pub(crate) mod hints;
pub(crate) mod input;
pub(crate) mod keybinds;
pub(crate) mod last_turn;
pub(crate) mod layout_text;
pub(crate) mod news;
pub(crate) mod outside;
pub(crate) mod pace;
pub(crate) mod pasted;
pub(crate) mod phones;
pub(crate) mod pictures;
pub(crate) mod projects;
pub(crate) mod recall;
pub(crate) mod saved;
pub(crate) mod search;
pub(crate) mod select;
pub(crate) mod settings;
pub(crate) mod side_questions;
pub(crate) mod skills;
pub(crate) mod spending;
pub(crate) mod steering;
pub(crate) mod subagents;
pub(crate) mod tabs;
pub(crate) mod terminals;
#[cfg(test)]
mod tests;
pub(crate) mod thread;
pub(crate) mod threads;
mod trust;
pub(crate) mod turns;
pub(crate) mod unkept;
pub(crate) mod updates;
pub(crate) mod usage;
pub(crate) mod voice;
pub(crate) mod windows;

use std::collections::BTreeMap;

use nsh_core::geometry::{Points, Size};
use nsh_core::prelude::SharedString;

use crate::agent::{Agent, Order, Report};
pub(crate) use crate::agent::{Millis, ThreadId};
use crate::editors::Editor;
pub(crate) use conversation::EntryId;
use folders::FileId;
pub(crate) use projects::{Project, ProjectId};
use saved::Work;
use settings::Settings;
use tabs::Kind;
use terminals::TerminalId;
pub(crate) use thread::{Desk, Status, Thread};
pub(crate) use windows::WindowId;
use windows::Windows;

pub(crate) struct Model {
    pub(crate) projects: Vec<Project>,
    /// Folders and threads that only a later version of the app can read.
    pub(crate) unread: saved::Unread,
    pub(crate) threads: BTreeMap<ThreadId, Thread>,
    /// The number of the next thread. None is given twice: what the views
    /// and the agents keep of a thread that is gone is not another's.
    next_thread: u32,
    /// The threads the user looked at, the last one first.
    pub(crate) recent: Vec<ThreadId>,
    pub(crate) offers: catalog::State,
    pub(crate) editors: editors::State,
    pub(crate) windows: Windows,
    pub(crate) settings: Settings,
    pub(crate) chrome: chrome::State,
    pub(crate) folders: folders::State,
    pub(crate) voice: voice::State,
    pub(crate) capri: capri::State,
    pub(crate) commands: commands::State,
    pub(crate) field: field::State,
    pub(crate) hints: hints::State,
    pub(crate) terminals: terminals::State,
    pub(crate) usage: usage::State,
    pub(crate) last_turns: last_turn::State,
    pub(crate) skills: skills::State,
    /// The list of tabs a key opened, and where the one picked goes.
    pub(crate) opening: Option<input::Opening>,
    pub(crate) pictures: pictures::State,
    pub(crate) background: background::State,
    pub(crate) search: search::State,
    pub(crate) aside: aside::State,
    pub(crate) news: news::State,
    pub(crate) unkept: unkept::State,
    pub(crate) phones: phones::State,
    pub(crate) updates: updates::State,
    /// On a phone, whose copy this is; none on the computer.
    pub(crate) computer: Option<computer::State>,
}

/// What the views, the keys and the agents tell the model.
#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Everything the agents reported since the last frame.
    Agents(Vec<Report>),
    Threads(threads::Message),
    Projects(projects::Message),
    Offers(catalog::Message),
    Editors(editors::Message),
    Windows(windows::Message),
    Settings(settings::Message),
    Chat(chat::Message),
    Chrome(chrome::Message),
    Folders(folders::Message),
    Voice(voice::Message),
    Capri(capri::Message),
    Commands(commands::Message),
    Field(field::Message),
    Hints(hints::Message),
    Terminals(terminals::Message),
    Usage(usage::Message),
    LastTurn(last_turn::Message),
    Background(background::Message),
    Skills(skills::Message),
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
    /// The system's clock was set this much later, or earlier for less
    /// than 0.
    ClockSet(Millis),
    Find(find::Message),
    Search(search::Message),
    Aside(aside::Message),
    News(news::Message),
    Outside(outside::Message),
    Context(context::Message),
    Unkept(unkept::Message),
    Phones(phones::Message),
    Computer(computer::Message),
    Pictures(pictures::Message),
    Updates(updates::Message),
}

/// What an update asks the store to do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Effect {
    /// Tells the agent of a thread.
    Order(Order),
    /// Has a title written for a thread whose agent does not do that.
    WriteTitle(ThreadId),
    /// Says [`threads::Message::GoOn`] of the thread after this long.
    GoOnAfter(ThreadId, Millis),
    /// Lets the user choose a folder.
    ChooseFolder(projects::Purpose),
    /// Looks up what is checked out in the folders.
    ReadBranches,
    /// Looks up these parts of the project's folder, each by itself, and of
    /// the files of it that are in sight ([`folders::wanted`]).
    LookAtFolder(ProjectId, Vec<folders::Part>),
    /// Looks up what is in this folder of the project's.
    ListFolder(ProjectId, SharedString),
    /// Looks up what is in this file.
    ReadFile(FileId),
    /// Lists the names of all that is in the project's folder, for `@` in a
    /// message.
    ListNames(ProjectId, hints::Again),
    /// Looks for the file that is typed after an `@`.
    FindNames,
    /// Looks what there is at this path, from the thread's folder on.
    CheckPath(ThreadId, String),
    /// Writes in the composer of the thread, as the user would.
    Write(ThreadId, field::Written),
    /// Asks what is left of the providers' limits.
    AskUsage,
    /// Asks for, downloads or gives a key to what turns speech into text.
    VoiceEngines(voice::engines::Task),
    /// Opens the folder or the file at the path in the editor.
    OpenIn(Editor, SharedString),
    /// Brings the window to the front. Where none is open, all of them are
    /// again.
    FocusWindow(WindowId),
    /// Gives the keyboard to the pane of the window that shows the tab.
    FocusPane(WindowId, Kind),
    /// The same at once, of a pane that is in front: it is to hear a key that
    /// is down now come up.
    HearKeyUp(WindowId, Kind),
    /// Makes the line of that pane bright for a moment: a key worked it.
    LightPane(WindowId, Kind),
    /// Lets the tab group of this id fill the window's workspace, or none.
    ZoomPane(WindowId, Option<u64>),
    FocusSearch(WindowId),
    /// Gives the keyboard to the composer of the thread.
    FocusComposer(ThreadId),
    /// Sends the thread's message this way once its field shows what is in
    /// the draft: it would not hear that it is empty again.
    SendSoon(ThreadId, steering::Way),
    /// Tells what hears the microphone.
    Voice(voice::Order),
    /// Tells what thinks and speaks for Capri.
    Capri(capri::Order),
    /// Opens the panel of the model in that composer.
    OpenSetup(ThreadId, commands::Choice),
    /// Opens the menu of what its agent may do there.
    OpenPermissions(ThreadId),
    /// Lets the user choose files to go with the thread's next message.
    ChooseFiles(ThreadId),
    /// Asks an agent which commands it has in the project's folder.
    AskCommands(ProjectId, Agent),
    /// Starts the user's shell in this folder.
    StartTerminal(TerminalId, SharedString),
    /// Looks whether something runs in it, which is to end.
    LookBeforeEnd(TerminalId),
    /// Ends it, and all that runs in it.
    EndTerminal(TerminalId),
    /// The window shows a terminal no more, which had the keyboard.
    LeaveTerminal(WindowId),
    /// Reads what the agents used from the files they keep.
    ReadUsage,
    SaveSettings,
    SaveLayout,
    /// Keeps the folders and the threads.
    SaveWork,
    ApplyTheme(crate::theme::Id),
    /// Keeps what the user and Capri said.
    SaveTalk,
    /// Notes how the folder of a thread is, for what a turn of it changes.
    NoteTurn(last_turn::Note),
    /// Deletes what was noted in this place.
    ForgetTurn(SharedString),
    /// Ends the app.
    Quit,
    /// Looks through all conversations for what is typed in the search of the
    /// window ([`search::wanted`]), or gives that up where nothing is.
    LookForWords(WindowId),
    /// Gives the keyboard to the strip that finds words in the thread.
    FocusFind(ThreadId),
    /// Has the strip of the thread rest for a moment, and dispatches
    /// [`find::Message::Rested`] then.
    RestFind(ThreadId),
    /// Starts the user's shell in this folder and types the project's command
    /// into it.
    StartRun(TerminalId, SharedString, SharedString),
    /// Types it now, whether the shell is ready or not.
    TypeRun(TerminalId),
    /// Tells the user what is new.
    News(news::Order),
    /// Asks an agent for its skills and MCP servers, or changes them.
    Skills(skills::Order),
    /// Tells the computer, on a phone.
    Computer(computer::Order),
    /// Tells a phone something out of its turn.
    Phones(phones::Order),
    /// Keeps which phones are paired.
    SavePhones,
    /// Looks for a newer release of the app, or has it come.
    Updates(updates::Order),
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
    let mut outcome = match message {
        Message::Agents(reports) => threads::reported(model, reports),
        Message::Threads(message) => threads::update(model, now, message),
        Message::Windows(message) => windows::update(model, message),
        Message::Projects(message) => projects::update(model, now, message),
        Message::Offers(message) => catalog::update(model, now, message),
        Message::Editors(message) => editors::update(model, message),
        Message::Settings(message) => settings::update(model, now, message),
        Message::Chat(message) => chat::update(model, message),
        Message::Chrome(message) => chrome::update(model, message),
        Message::Folders(message) => folders::update(model, message),
        Message::Voice(message) => voice::update(model, now, message),
        Message::Capri(message) => capri::update(model, now, message),
        Message::Commands(message) => commands::update(model, now, message),
        Message::Field(message) => field::update(model, now, message),
        Message::Hints(message) => hints::update(model, now, message),
        Message::Terminals(message) => terminals::update(model, now, message),
        Message::Usage(message) => usage::update(model, now, message),
        Message::LastTurn(message) => last_turn::update(model, message),
        Message::Background(message) => background::update(model, now, message),
        Message::Skills(message) => skills::update(model, now, message),
        Message::Key {
            window,
            action,
            area,
        } => model.key_pressed(now, window, action, area).into(),
        Message::Picked { pick, area } => model.picked(now, pick, area).into(),
        Message::ClockSet(by) => model.clock_set(now, by),
        Message::Find(message) => find::update(model, message),
        Message::Search(message) => search::update(model, message),
        Message::Aside(message) => {
            let goes = computer::does::goes_aside(model, &message);
            let outcome = aside::update(model, now, message);
            model.went(now, goes, outcome.reach);
            outcome
        }
        Message::News(message) => news::update(model, message),
        Message::Outside(message) => outside::update(model, now, message),
        Message::Context(message) => context::update(model, message),
        Message::Unkept(message) => unkept::update(model, message),
        Message::Computer(message) => computer::update(model, now, message),
        Message::Phones(message) => phones::update(model, now, message),
        Message::Pictures(message) => pictures::update(model, message),
        Message::Updates(message) => updates::update(model, now, message),
    };
    // What the computer minds, a phone is told of.
    let is_computer = model.computer.is_none();
    let minds = [trust::mind, voice::mind, capri::mind];
    for mind in minds.into_iter().filter(|_| is_computer) {
        if let Some(effects) = mind(model, now) {
            outcome.reach = Reach::Model;
            outcome.effects.extend(effects);
        }
    }
    let to_front = |effect: &Effect| matches!(effect, Effect::FocusWindow(_));
    if model.background.away && outcome.effects.iter().any(to_front) {
        model.come_back();
        outcome.reach = Reach::Model;
    }
    if find::follow(model, &mut outcome.effects) {
        outcome.reach = Reach::Model;
    }
    // Before the thread in front is looked at, which has no news any more.
    if is_computer && (outcome.reach == Reach::Model || model.news.is_due(now)) {
        let effects = news::mind(model, now);
        // Capri tells some of it, which her views show.
        if effects.iter().any(|of| matches!(of, Effect::Capri(_))) {
            outcome.reach = Reach::Model;
        }
        outcome.effects.extend(effects);
    }
    if outcome.reach == Reach::Model {
        model.look_at_focused();
    }
    if outcome.reach != Reach::Entries {
        if is_computer {
            if let Some(effects) = model.follow_turns(now) {
                outcome.reach = Reach::Model;
                outcome.effects.extend(effects);
            }
            outcome.effects.extend(model.see_folders());
            outcome.effects.extend(model.see_usage(now));
        }
        if let Some(effects) = model.follow_typing(now) {
            outcome.reach = Reach::Model;
            outcome.effects.extend(effects);
        }
    }
    outcome.effects.extend(computer::mind(model));
    outcome
}

impl Model {
    /// The app as the last run left it, if there was one. `epoch` is when
    /// this one started, in milliseconds of the system's clock.
    pub(crate) fn new(
        settings: Settings,
        work: &Work,
        epoch: Millis,
        layout: Option<&windows::SavedLayout>,
    ) -> Self {
        let threads: BTreeMap<_, _> = work.threads(epoch).map(|of| (of.id, of)).collect();
        let mut recent: Vec<ThreadId> = threads
            .values()
            .filter(|thread| !thread.archived && thread.parent.is_none())
            .map(|thread| thread.id)
            .collect();
        recent.sort_by_key(|id| std::cmp::Reverse(threads[id].changed_at));
        let unread = work.unread();
        let listed = |id| {
            let thread = threads.get(&id);
            thread.map_or_else(|| unread.title(id).is_some(), |of| !of.archived)
        };
        let windows = Windows::restored(layout, listed);
        let mut model = Self {
            projects: work.projects(),
            unread,
            next_thread: work.next_thread(),
            threads,
            recent,
            offers: catalog::State::default(),
            editors: editors::State::default(),
            windows,
            settings,
            chrome: chrome::State::default(),
            folders: folders::State::default(),
            voice: voice::State::default(),
            capri: capri::State::default(),
            commands: commands::State::default(),
            field: field::State::default(),
            hints: hints::State::default(),
            terminals: terminals::State::default(),
            usage: usage::State::default(),
            last_turns: work.last_turns(epoch),
            skills: skills::State::default(),
            opening: None,
            pictures: pictures::State::default(),
            background: background::State::default(),
            search: search::State::default(),
            aside: aside::State::default(),
            news: news::State::default(),
            unkept: unkept::State::default(),
            phones: phones::State::default(),
            updates: updates::State::default(),
            computer: None,
        };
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
    /// read, and it is the last one used. One in front on a phone is read too.
    pub(crate) fn look_at_focused(&mut self) {
        let on_phones: Vec<_> = phones::looked_at(self).collect();
        for id in on_phones {
            if let Some(thread) = self.threads.get_mut(&id) {
                thread.seen();
            }
        }
        let front = self
            .windows
            .focused()
            .and_then(|window| select::focused(self, window));
        let Some(Kind::Thread(id)) = front else {
            return;
        };
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        thread.seen();
        // One that was handed its work is a part of the thread it is of.
        let id = subagents::top(self, id);
        if self.recent.first() != Some(&id) {
            self.recent.retain(|&other| other != id);
            self.recent.insert(0, id);
        }
    }
}
