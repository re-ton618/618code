//! The app's windows, each with a workspace of its own: which tabs are open
//! where, and how they go from one window to another. A tab is open once
//! across all of them.
//!
//! The main window is always there. Another is made by a tab that leaves
//! its window and goes with its last tab; closed, it gives its tabs back to
//! the main one. As the main one closes the app quits, or goes on without
//! any of them ([`super::background`]).

use nsh_base::dock::DockNode;
use nsh_core::element::Placement;
use nsh_core::geometry::{Points, Size};
use serde::{Deserialize, Serialize};

use super::layout_text::{decode, encode};
use super::tabs::{self, Kind, Message as TabMessage};
use super::{Effect, Model, Outcome, Reach, ThreadId};
use crate::readable::{List, Readable};

/// The share of its window a sidebar takes, at first and at its ends.
const SIDEBAR_SHARE: f32 = 0.18;
const LEAST_SIDEBAR_SHARE: f32 = 0.15;
const MOST_SIDEBAR_SHARE: f32 = 0.33;
/// The least it takes in points, whatever its share: a title has room.
const LEAST_SIDEBAR: f32 = 200.0;

/// What the main window shows the first time.
const FIRST_LAYOUT: &str = "h(t(agents*))";

/// Given once in a run, and kept in the saved layout: the system knows the
/// window's place by it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub(crate) struct WindowId(pub(crate) u32);

impl WindowId {
    pub(crate) const MAIN: Self = Self(0);

    pub(crate) fn is_main(self) -> bool {
        self == Self::MAIN
    }

    /// What the system knows it by.
    pub(crate) fn name(self) -> String {
        match self {
            Self::MAIN => "main".to_owned(),
            Self(number) => format!("window-{number}"),
        }
    }
}

pub(crate) struct Window {
    pub(crate) id: WindowId,
    pub(crate) tabs: tabs::State,
    /// The threads, on the left.
    pub(crate) sidebar: Sidebar,
    /// The folder of its current thread, on the right, and what it shows
    /// of it.
    pub(crate) folder: Sidebar,
    pub(crate) page: Page,
    /// Which changes the second page has.
    pub(crate) since: Since,
}

/// The sidebars a window has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Region {
    Threads,
    Folder,
}

/// What the sidebar on the right shows of a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Page {
    #[default]
    Files,
    Git,
}

/// Since when what changed in a folder is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Since {
    #[default]
    Commit,
    /// Since the last turn of the window's current thread began.
    Turn,
}

impl Window {
    fn new(id: WindowId, tabs: tabs::State, sidebar: Sidebar) -> Self {
        Self {
            id,
            tabs,
            sidebar,
            folder: Sidebar::default(),
            page: Page::default(),
            since: Since::default(),
        }
    }

    pub(crate) fn sidebar(&self, region: Region) -> &Sidebar {
        match region {
            Region::Threads => &self.sidebar,
            Region::Folder => &self.folder,
        }
    }

    fn sidebar_mut(&mut self, region: Region) -> &mut Sidebar {
        match region {
            Region::Threads => &mut self.sidebar,
            Region::Folder => &mut self.folder,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sidebar {
    pub(crate) shown: bool,
    /// While the window is too narrow to begin with one, or to have two:
    /// whether it was opened there. What the user chose for a wide window waits.
    #[serde(skip)]
    pub(crate) narrow: Option<bool>,
    /// Of the window's width.
    share: f32,
    /// How wide it was dragged, in points, while its share of the window
    /// was less than the least it takes. The share, chosen for a wider
    /// window, waits.
    #[serde(skip)]
    dragged: Option<f32>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self::new(false)
    }
}

impl Sidebar {
    const fn new(shown: bool) -> Self {
        Self {
            shown,
            narrow: None,
            share: SIDEBAR_SHARE,
            dragged: None,
        }
    }

    /// That of the threads in the main window, the first time.
    const fn first() -> Self {
        Self::new(true)
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.narrow.unwrap_or(self.shown)
    }

    /// The least and the most it takes of a window `window` wide.
    pub(crate) fn range(window: f32) -> (f32, f32) {
        let of = |share: f32| (window * share).round().max(LEAST_SIDEBAR);
        (of(LEAST_SIDEBAR_SHARE), of(MOST_SIDEBAR_SHARE))
    }

    /// How wide it is in a window `window` wide.
    pub(crate) fn width(&self, window: f32) -> f32 {
        let (least, most) = Self::range(window);
        let width = if self.is_held(window) {
            self.dragged.unwrap_or(least)
        } else {
            (window * self.share).round()
        };
        width.clamp(least, most)
    }

    /// Whether its share of the window is less than the least it takes.
    fn is_held(&self, window: f32) -> bool {
        (window * self.share).round() < LEAST_SIDEBAR
    }

    /// As it was kept, its share one it can have.
    fn in_range(self) -> Self {
        Self {
            share: self.share.clamp(LEAST_SIDEBAR_SHARE, MOST_SIDEBAR_SHARE),
            ..self
        }
    }

    /// It was dragged to be `width` wide.
    fn drag(&mut self, width: f32, window: f32) {
        if self.is_held(window) {
            self.dragged = Some(width);
        } else {
            self.share = (width / window).clamp(LEAST_SIDEBAR_SHARE, MOST_SIDEBAR_SHARE);
        }
    }
}

pub(crate) struct Windows {
    /// The main window, then the others as they were made.
    list: Vec<Window>,
    /// The one with the keyboard, while the app has it.
    focused: Option<WindowId>,
    next: u32,
}

/// The windows as they are kept for the next run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedLayout {
    windows: List<SavedWindow>,
}

impl Readable for SavedLayout {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedWindow {
    id: WindowId,
    /// Its tab groups ([`super::layout_text`]).
    layout: String,
    /// The slug of its focused tab.
    focus: Option<String>,
    #[serde(default = "Sidebar::first")]
    sidebar: Sidebar,
    /// Layouts of before there was one have none.
    #[serde(default)]
    folder: Sidebar,
    #[serde(default)]
    page: Page,
    #[serde(default)]
    since: Since,
}

impl Readable for SavedWindow {
    const NEEDS: &'static [&'static str] = &["id", "layout"];
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Something within a window's workspace.
    Tabs(WindowId, TabMessage),
    /// Shows the tab where it is open, bringing that window to the front,
    /// or opens it in this one.
    Show(WindowId, Kind),
    /// Opens the tab in this window, in the group `beside` is in, taking it
    /// from wherever it is open (that group's + menu).
    OpenBeside {
        window: WindowId,
        kind: Kind,
        beside: Option<Kind>,
    },
    /// Opens the tab in this window in a pane of its own, taking it from
    /// wherever it is open.
    OpenAside {
        window: WindowId,
        kind: Kind,
        side: Placement,
        area: Size<Points>,
    },
    /// The tab goes to another window, or to a new one: dragged out of its
    /// window, or by its menu or a key.
    Moved(Kind, Option<WindowId>),
    /// The user closed the window.
    Closed(WindowId),
    /// The window got the keyboard, or lost it.
    Focused(WindowId),
    Blurred(WindowId),
    SidebarToggled(WindowId, Region),
    /// The window became too narrow to begin with a sidebar, or no longer
    /// is.
    SidebarsNarrowed(WindowId, bool),
    PageChosen(WindowId, Page),
    /// The sidebar was dragged to be this wide, in a window as wide as
    /// `of`.
    SidebarSized {
        window: WindowId,
        region: Region,
        width: f32,
        of: f32,
    },
    SinceChosen(WindowId, Since),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Tabs(window, message) => {
            // The pointer over the pane that has the focus already.
            if let TabMessage::Focus(kind) = message
                && model
                    .windows
                    .get(window)
                    .is_none_or(|window| window.tabs.focus() == Some(kind))
            {
                return Reach::Nothing.into();
            }
            model.arrange(window, message).into()
        }
        Message::Show(window, kind) => model.show(window, kind).into(),
        Message::OpenBeside {
            window,
            kind,
            beside,
        } => {
            let mut effects = model.take(window, kind);
            let message = match beside {
                Some(beside) => TabMessage::OpenBeside { kind, beside },
                None => TabMessage::Open(kind),
            };
            effects.extend(model.arrange(window, message));
            effects.into()
        }
        Message::OpenAside {
            window,
            kind,
            side,
            area,
        } => {
            let mut effects = model.take(window, kind);
            effects.extend(model.arrange(window, TabMessage::OpenAside { kind, side, area }));
            effects.into()
        }
        Message::Moved(kind, to) => model.move_tab(kind, to).into(),
        Message::Closed(window) => model.close_window(window).into(),
        // The user may have been at the folders since.
        Message::Focused(window) => {
            let mut effects = model.look_at_seen();
            effects.push(Effect::ReadBranches);
            Outcome {
                reach: model.windows.has_keyboard(Some(window)),
                effects,
            }
        }
        // The one that got it may have said so first.
        Message::Blurred(window) if model.windows.focused == Some(window) => {
            model.windows.has_keyboard(None).into()
        }
        Message::Blurred(_) => Reach::Nothing.into(),
        Message::SidebarToggled(window, region) => {
            let Some(window) = model.windows.get_mut(window) else {
                return Reach::Nothing.into();
            };
            let sidebar = window.sidebar_mut(region);
            if let Some(opened) = sidebar.narrow {
                // There is room for one.
                window.sidebar.narrow = Some(false);
                window.folder.narrow = Some(false);
                window.sidebar_mut(region).narrow = Some(!opened);
                return Reach::Model.into();
            }
            sidebar.shown = !sidebar.shown;
            vec![Effect::SaveLayout].into()
        }
        Message::SidebarsNarrowed(window, narrow) => match model.windows.get_mut(window) {
            Some(window) if window.sidebar.narrow.is_some() != narrow => {
                window.sidebar.narrow = narrow.then_some(false);
                window.folder.narrow = narrow.then_some(false);
                Reach::Model.into()
            }
            _ => Reach::Nothing.into(),
        },
        Message::PageChosen(window, page) => {
            let Some(window) = model.windows.get_mut(window) else {
                return Reach::Nothing.into();
            };
            window.page = page;
            vec![Effect::SaveLayout].into()
        }
        Message::SidebarSized {
            window,
            region,
            width,
            of,
        } => {
            let Some(window) = model.windows.get_mut(window) else {
                return Reach::Nothing.into();
            };
            window.sidebar_mut(region).drag(width, of);
            vec![Effect::SaveLayout].into()
        }
        Message::SinceChosen(window, since) => {
            let Some(window) = model.windows.get_mut(window) else {
                return Reach::Nothing.into();
            };
            window.since = since;
            vec![Effect::SaveLayout].into()
        }
    }
}

impl Windows {
    /// The windows `layout` tells of, without the tabs of threads that are
    /// gone (`exists` tells) and the extra windows that leaves empty.
    pub(super) fn restored(
        layout: Option<&SavedLayout>,
        exists: impl Fn(ThreadId) -> bool,
    ) -> Self {
        let mut windows = Self {
            list: Vec::new(),
            focused: Some(WindowId::MAIN),
            next: 1,
        };
        for saved in layout.iter().flat_map(|layout| &layout.windows.read) {
            if windows.get(saved.id).is_some() || saved.id.is_main() != windows.list.is_empty() {
                log::warn!("618code: a saved window is passed over");
                continue;
            }
            let node = decode(&saved.layout).unwrap_or_else(|error| {
                log::warn!("618code: a saved layout is passed over: {error}");
                DockNode::default()
            });
            let mut tabs = tabs::State::from_node(&node);
            tabs.retain(|kind| {
                kind.thread().is_none_or(&exists) && windows.window_of(kind).is_none()
            });
            if let Some(kind) = saved.focus.as_deref().and_then(Kind::from_slug) {
                tabs.update(TabMessage::Focus(kind));
            }
            if tabs.focus().is_none() && !saved.id.is_main() {
                continue;
            }
            windows.next = windows.next.max(saved.id.0 + 1);
            windows.list.push(Window {
                id: saved.id,
                tabs,
                sidebar: saved.sidebar.in_range(),
                folder: saved.folder.in_range(),
                page: saved.page,
                since: saved.since,
            });
        }
        if windows.list.is_empty() {
            let first = decode(FIRST_LAYOUT).expect("the first layout is one");
            let tabs = tabs::State::from_node(&first);
            let main = Window::new(WindowId::MAIN, tabs, Sidebar::first());
            windows.list.push(main);
        }
        windows
    }

    /// What is to be kept, of the tabs that `keeps` takes; without the extra
    /// windows that have nothing else.
    fn saved(&self, keeps: impl Fn(Kind) -> bool) -> SavedLayout {
        let kept = self.list.iter().filter_map(|window| {
            let mut tabs = window.tabs.clone();
            tabs.retain(&keeps);
            if tabs.focus().is_none() && !window.id.is_main() {
                return None;
            }
            Some(SavedWindow {
                id: window.id,
                layout: encode(&tabs.layout().center),
                focus: tabs.focus().map(Kind::slug),
                sidebar: window.sidebar,
                folder: window.folder,
                page: window.page,
                since: window.since,
            })
        });
        SavedLayout {
            windows: kept.collect::<Vec<_>>().into(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Window> {
        self.list.iter()
    }

    pub(crate) fn get(&self, id: WindowId) -> Option<&Window> {
        self.list.iter().find(|window| window.id == id)
    }

    pub(super) fn get_mut(&mut self, id: WindowId) -> Option<&mut Window> {
        self.list.iter_mut().find(|window| window.id == id)
    }

    pub(crate) fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    pub(super) fn has_keyboard(&mut self, window: Option<WindowId>) -> Reach {
        if self.focused == window {
            return Reach::Nothing;
        }
        self.focused = window;
        Reach::Model
    }

    /// The window the tab is open in.
    pub(crate) fn window_of(&self, kind: Kind) -> Option<WindowId> {
        self.list
            .iter()
            .find(|window| window.tabs.is_open(kind))
            .map(|window| window.id)
    }

    /// The windows a tab of `than` can go to.
    pub(crate) fn others(&self, than: WindowId) -> impl Iterator<Item = &Window> {
        self.list.iter().filter(move |window| window.id != than)
    }
}

impl Model {
    /// The windows as they are to be there again. A file that is open is of
    /// this run alone, and so is an agent that a thread's own handed work to.
    pub(crate) fn layout(&self) -> SavedLayout {
        self.windows.saved(|kind| match kind {
            Kind::File(_) => false,
            Kind::Thread(id) => {
                let thread = self.threads.get(&id);
                thread.is_none_or(|thread| thread.parent.is_none() || thread.is_side_questions())
            }
            Kind::Agents | Kind::Settings | Kind::Usage | Kind::Capri => true,
        })
    }

    /// Changes the workspace of `window`. An extra window that loses its
    /// last tab goes.
    pub(super) fn arrange(&mut self, window: WindowId, message: TabMessage) -> Vec<Effect> {
        let Some(of) = self.windows.get_mut(window) else {
            return Vec::new();
        };
        let (zoomed, focus) = (of.tabs.zoomed(), of.tabs.focus());
        let changed = of.tabs.update(message).persist;
        let mut effects = Vec::new();
        if changed || of.tabs.focus() != focus {
            effects.push(Effect::SaveLayout);
        }
        if of.tabs.zoomed() != zoomed {
            effects.push(Effect::ZoomPane(window, of.tabs.zoomed()));
        }
        if changed {
            if of.tabs.focus().is_none() && !window.is_main() {
                self.remove_window(window);
            }
            self.forget_unused();
            effects.extend(self.leave_closed());
        }
        effects
    }

    /// Shows the tab where it is open, or opens it in `window`.
    pub(super) fn show(&mut self, window: WindowId, kind: Kind) -> Vec<Effect> {
        let home = self.windows.window_of(kind).unwrap_or(window);
        let mut effects = self.arrange(home, TabMessage::Open(kind));
        if self.windows.focused != Some(home) {
            effects.push(Effect::FocusWindow(home));
        }
        effects
    }

    /// Takes the tab out of the window it is open in, unless that is
    /// `window`, which is to have it.
    fn take(&mut self, window: WindowId, kind: Kind) -> Vec<Effect> {
        match self.windows.window_of(kind) {
            Some(home) if home != window => self.give_up(home, kind),
            _ => Vec::new(),
        }
    }

    /// Closes the tab in `window`, which is about to be opened in another.
    fn give_up(&mut self, window: WindowId, kind: Kind) -> Vec<Effect> {
        let Some(of) = self.windows.get_mut(window) else {
            return Vec::new();
        };
        let zoomed = of.tabs.zoomed();
        of.tabs.update(TabMessage::Close(kind));
        if of.tabs.focus().is_none() && !window.is_main() {
            self.remove_window(window);
        } else if of.tabs.zoomed() != zoomed {
            let zoomed = of.tabs.zoomed();
            return vec![Effect::ZoomPane(window, zoomed)];
        }
        Vec::new()
    }

    /// Moves an open tab to `to`, or to a new window.
    pub(super) fn move_tab(&mut self, kind: Kind, to: Option<WindowId>) -> Vec<Effect> {
        let Some(from) = self.windows.window_of(kind) else {
            return Vec::new();
        };
        let to = match to {
            Some(to) if to == from || self.windows.get(to).is_none() => return Vec::new(),
            Some(to) => to,
            None => {
                let of = self.windows.get(from);
                // Alone in a window of its own already.
                if !from.is_main() && of.is_some_and(|of| of.tabs.kinds() == [kind]) {
                    return Vec::new();
                }
                let id = WindowId(self.windows.next);
                self.windows.next += 1;
                let new = Window::new(id, tabs::State::default(), Sidebar::default());
                self.windows.list.push(new);
                id
            }
        };
        let mut effects = self.give_up(from, kind);
        effects.extend(self.arrange(to, TabMessage::Open(kind)));
        effects.push(Effect::FocusWindow(to));
        effects
    }

    /// An extra window was closed: the main one gets its tabs, in their
    /// order, after its own.
    fn close_window(&mut self, window: WindowId) -> Vec<Effect> {
        if window.is_main() {
            return Vec::new();
        }
        let Some(gone) = self.remove_window(window) else {
            return Vec::new();
        };
        if let Some(main) = self.windows.get_mut(WindowId::MAIN) {
            main.tabs.adopt(gone.tabs.kinds());
        }
        vec![Effect::SaveLayout]
    }

    fn remove_window(&mut self, window: WindowId) -> Option<Window> {
        let list = &mut self.windows.list;
        let at = list.iter().position(|of| of.id == window)?;
        let gone = list.remove(at);
        if self.windows.focused == Some(window) {
            self.windows.focused = Some(WindowId::MAIN);
        }
        if self.opening.is_some_and(|opening| opening.window == window) {
            self.opening = None;
        }
        self.pictures.leave(window);
        self.terminals.leave(window);
        Some(gone)
    }

    /// Threads nothing was ever said in, typed or to be sent, go with their tab, and
    /// so does what a tab showed of a file.
    fn forget_unused(&mut self) {
        let windows = &self.windows;
        self.threads.retain(|&id, thread| {
            thread.begun()
                || thread.parent.is_some()
                || !thread.desk.draft.is_empty()
                || !thread.queue.is_empty()
                || windows.window_of(Kind::Thread(id)).is_some()
        });
        let threads = &self.threads;
        self.recent.retain(|id| threads.contains_key(id));
        let is_open = |id| windows.window_of(Kind::File(id)).is_some();
        self.folders.keep(is_open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Message as ModelMessage, update};

    #[test]
    fn a_narrow_window_has_a_choice_of_its_own_about_the_sidebar() {
        let mut model = crate::testing::world();
        let mut send = |message| {
            let effects = update(&mut model, 0, ModelMessage::Windows(message)).effects;
            let sidebar = model.windows.get(WindowId::MAIN).unwrap().sidebar;
            (sidebar.is_shown(), sidebar.shown, effects.is_empty())
        };
        // It closes as the window gets narrow, and what is kept stays.
        let narrowed = |narrow| Message::SidebarsNarrowed(WindowId::MAIN, narrow);
        let toggled = || Message::SidebarToggled(WindowId::MAIN, Region::Threads);
        assert_eq!(send(narrowed(true)), (false, true, true));
        assert_eq!(send(toggled()), (true, true, true));
        // Still narrow: what was opened stays.
        assert_eq!(send(narrowed(true)), (true, true, true));
        assert_eq!(send(toggled()), (false, true, true));
        // Wide again, it is as it was there.
        assert_eq!(send(narrowed(false)), (true, true, true));
        assert_eq!(send(toggled()), (false, false, false));
        assert_eq!(send(narrowed(true)), (false, false, true));
        assert_eq!(send(narrowed(false)), (false, false, true));
    }

    #[test]
    fn a_narrow_window_has_room_for_one_sidebar() {
        let mut model = crate::testing::world();
        let mut send = |message| {
            update(&mut model, 0, ModelMessage::Windows(message));
            let window = model.windows.get(WindowId::MAIN).unwrap();
            [Region::Threads, Region::Folder].map(|region| window.sidebar(region).is_shown())
        };
        let toggled = |region| Message::SidebarToggled(WindowId::MAIN, region);
        assert_eq!(send(toggled(Region::Folder)), [true, true]);
        let narrowed = |narrow| Message::SidebarsNarrowed(WindowId::MAIN, narrow);
        assert_eq!(send(narrowed(true)), [false, false]);
        assert_eq!(send(toggled(Region::Threads)), [true, false]);
        assert_eq!(send(toggled(Region::Folder)), [false, true]);
        assert_eq!(send(toggled(Region::Folder)), [false, false]);
        assert_eq!(send(narrowed(false)), [true, true]);
    }

    #[test]
    fn a_sidebar_at_its_least_is_dragged_for_that_window_alone() {
        let mut sidebar = Sidebar::new(true);
        assert_eq!(sidebar.width(1_400.0), 252.0);
        assert_eq!(sidebar.width(900.0), 200.0);
        sidebar.drag(290.0, 900.0);
        assert_eq!(sidebar.width(900.0), 290.0);
        assert_eq!(sidebar.width(1_400.0), 252.0);

        // A wide one shares what it is given, down to the least and back.
        sidebar.drag(420.0, 1_400.0);
        assert_eq!(sidebar.width(2_000.0), 600.0);
        sidebar.drag(200.0, 1_200.0);
        assert_eq!(sidebar.width(1_200.0), 200.0);
        sidebar.drag(300.0, 1_200.0);
        assert_eq!(sidebar.width(1_600.0), 400.0);
        // No more than its most, however it was dragged.
        assert_eq!(sidebar.width(620.0), 205.0);
    }
}
