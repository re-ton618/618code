//! The tabs of one window: tab groups side by side or stacked in splits,
//! each showing one of its tabs, as the dock area draws and rearranges them
//! (its layout algebra, `nsh_base::dock`, is plain data). That a tab is open
//! once across all windows is [`super::windows`]' to keep.

mod replacing;
mod tiling;

use nsh_base::dock::{
    DockAreaLayout, DockNode, InsertTarget, NodeId, PaneRef, PaneTree, PanelId, RootKind,
};
use nsh_core::element::Placement;
use nsh_core::geometry::{Points, Size};

use super::ThreadId;
use super::folders::FileId;

pub(crate) use tiling::Tile;

/// What the slug of a thread's tab begins with, before the thread's number.
const THREAD_SLUG: &str = "thread-";
/// The same of a file's.
const FILE_SLUG: &str = "file-";

/// What a tab is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// The conversation of a thread.
    Thread(ThreadId),
    Settings,
    /// Every thread at once.
    Agents,
    /// A file, or its changes ([`super::folders`]). Not kept for the next
    /// run.
    File(FileId),
    /// What the agents used ([`super::usage`]).
    Usage,
    /// The talk with Capri.
    Capri,
}

impl Kind {
    pub(crate) fn thread(self) -> Option<ThreadId> {
        match self {
            Self::Thread(thread) => Some(thread),
            Self::Settings | Self::Agents | Self::File(_) | Self::Usage | Self::Capri => None,
        }
    }

    /// The tab's name in a saved layout, and the key of its panel.
    pub(crate) fn slug(self) -> String {
        match self {
            Self::Thread(ThreadId(number)) => format!("{THREAD_SLUG}{number}"),
            Self::Settings => "settings".to_owned(),
            Self::Agents => "agents".to_owned(),
            Self::File(FileId(number)) => format!("{FILE_SLUG}{number}"),
            Self::Usage => "usage".to_owned(),
            Self::Capri => "capri".to_owned(),
        }
    }

    pub(crate) fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "settings" => Some(Self::Settings),
            "agents" => Some(Self::Agents),
            "usage" => Some(Self::Usage),
            "capri" => Some(Self::Capri),
            _ => {
                let number = |start| slug.strip_prefix(start)?.parse().ok();
                let thread = number(THREAD_SLUG).map(|of| Self::Thread(ThreadId(of)));
                thread.or_else(|| number(FILE_SLUG).map(|of| Self::File(FileId(of))))
            }
        }
    }

    /// The dock area's panel of this tab.
    pub(crate) fn panel(self) -> PanelId {
        PanelId::from(self.slug())
    }

    /// The tab of a panel of the dock area.
    pub(crate) fn of(panel: &PanelId) -> Option<Self> {
        Self::from_slug(panel.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Forward,
    Backward,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Shows the tab where it is open, or opens it in the focused group.
    Open(Kind),
    /// Opens `kind` in the group `beside` is in (that group's + menu),
    /// taking it out of another group it is open in.
    OpenBeside {
        kind: Kind,
        beside: Kind,
    },
    Close(Kind),
    /// Closes `old` and opens `new`, which is open nowhere, in its place.
    Replace {
        old: Kind,
        new: Kind,
    },
    /// The pointer was used on this tab or in its body: its group has the
    /// focus.
    Focus(Kind),
    /// The dock area rearranged the workspace (a tab dragged or pressed, a
    /// split resized): the whole layout after it.
    Arranged(DockNode),
    /// Shows the next tab of the focused group.
    Cycle(Direction),
    /// Closes the focused tab.
    CloseActive,
    /// Rearranges the panes of a workspace laid out as large as `area`.
    Tile {
        tile: Tile,
        area: Size<Points>,
    },
    /// Opens `kind`, or moves it from where it is open, in a pane of its
    /// own on the half at `side` of the focused one, in a workspace laid
    /// out as large as `area`.
    OpenAside {
        kind: Kind,
        side: Placement,
        area: Size<Points>,
    },
}

/// A tab group: its tabs in order, and which of them shows.
struct Group {
    node: NodeId,
    tabs: Vec<Kind>,
    shown: usize,
}

impl Group {
    fn shown(&self) -> Option<Kind> {
        self.tabs.get(self.shown).copied()
    }
}

#[derive(Clone)]
pub(crate) struct State {
    /// The tab groups and the splits they sit in.
    tree: PaneTree,
    /// The tab the keyboard acts on and new tabs open beside: one that
    /// shows in its group, or none with no tab open.
    focus: Option<Kind>,
    /// The group that fills the workspace, while one does: the focused one.
    zoomed: Option<NodeId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) persist: bool,
}

/// A workspace with no tab.
impl Default for State {
    fn default() -> Self {
        Self::from_node(&DockNode::default())
    }
}

impl State {
    /// The workspace `node` describes, its first group focused.
    pub(crate) fn from_node(node: &DockNode) -> Self {
        let mut state = Self {
            tree: PaneTree::from_node(node, RootKind::Split),
            focus: None,
            zoomed: None,
        };
        state.settle_focus(None);
        state
    }

    /// The layout the dock area draws.
    pub(crate) fn layout(&self) -> DockAreaLayout {
        DockAreaLayout::new(self.tree.to_node())
    }

    pub(crate) fn focus(&self) -> Option<Kind> {
        self.focus
    }

    /// The dock area's id of the group that fills the workspace, while one
    /// does.
    pub(crate) fn zoomed(&self) -> Option<u64> {
        self.zoomed.map(NodeId::as_u64)
    }

    /// The dock area's id of every group, and the tab it shows.
    pub(crate) fn panes(&self) -> Vec<(u64, Kind)> {
        self.groups()
            .iter()
            .filter_map(|group| Some((group.node.as_u64(), group.shown()?)))
            .collect()
    }

    /// Whether the tab of `kind` is open, shown or not.
    pub(crate) fn is_open(&self, kind: Kind) -> bool {
        self.group_of(kind).is_some()
    }

    /// Whether `kind` is the tab its group shows.
    pub(crate) fn shows(&self, kind: Kind) -> bool {
        let mut shows = false;
        self.tree.root().walk(&mut |node| {
            if let PaneRef::Tabs { panels, active_ix } = node.kind() {
                shows |= panels.get(active_ix).and_then(Kind::of) == Some(kind);
            }
        });
        shows
    }

    /// Every open tab, in the order the workspace lays them out.
    pub(crate) fn kinds(&self) -> Vec<Kind> {
        self.groups()
            .into_iter()
            .flat_map(|group| group.tabs)
            .collect()
    }

    /// Puts `kinds`, given up by another window, after the tabs of the
    /// focused group. What shows stays, unless nothing did.
    pub(crate) fn adopt(&mut self, kinds: impl IntoIterator<Item = Kind>) {
        for kind in kinds {
            match self.focused_group() {
                Some(group) => {
                    let target = InsertTarget::Tabs {
                        node: group.node,
                        ix: None,
                        activate: false,
                    };
                    self.tree.move_panel(kind.panel(), target);
                }
                None => self.place(kind, None),
            }
        }
    }

    /// Closes the tabs `keeps` refuses.
    pub(crate) fn retain(&mut self, keeps: impl Fn(Kind) -> bool) {
        for kind in self.kinds() {
            if !keeps(kind) {
                self.close(kind);
            }
        }
    }

    pub(crate) fn update(&mut self, message: Message) -> Outcome {
        let before = self.tree.clone();

        match message {
            Message::Open(kind) => match self.group_of(kind) {
                Some(group) => self.show(&group, kind),
                None => self.place(kind, self.focus),
            },
            Message::OpenBeside { kind, beside } => self.place(kind, Some(beside)),
            Message::Close(kind) => self.close(kind),
            Message::Replace { old, new } => self.replace(old, new),
            Message::Focus(kind) => {
                if let Some(group) = self.group_of(kind) {
                    self.focus = group.shown();
                }
            }
            Message::Arranged(layout) => self.arrange(&layout),
            Message::Cycle(direction) => self.cycle(direction),
            Message::CloseActive => {
                if let Some(focus) = self.focus {
                    self.close(focus);
                }
            }
            Message::Tile { tile, area } => self.tile(tile, area),
            Message::OpenAside { kind, side, area } => self.open_aside(kind, side, area),
        }

        // What the focus went to is to be seen.
        if self.zoomed.is_some() && self.zoomed != self.focused_group().map(|group| group.node) {
            self.zoomed = None;
        }
        Outcome {
            persist: self.tree != before,
        }
    }

    /// Every tab group, in the order the workspace lays them out.
    fn groups(&self) -> Vec<Group> {
        let mut groups = Vec::new();
        self.tree.root().walk(&mut |node| {
            if let PaneRef::Tabs { panels, active_ix } = node.kind() {
                groups.push(Group {
                    node: node.id(),
                    tabs: panels.iter().filter_map(Kind::of).collect(),
                    shown: active_ix,
                });
            }
        });
        groups
    }

    fn group_of(&self, kind: Kind) -> Option<Group> {
        self.groups()
            .into_iter()
            .find(|group| group.tabs.contains(&kind))
    }

    fn show(&mut self, group: &Group, kind: Kind) {
        if let Some(index) = group.tabs.iter().position(|&tab| tab == kind) {
            self.tree.set_active(group.node, index);
            self.focus = Some(kind);
        }
    }

    /// Puts `kind` last in the group `beside` is in (the first group
    /// without one, a new group with none) and shows it there.
    fn place(&mut self, kind: Kind, beside: Option<Kind>) {
        let group = beside
            .and_then(|beside| self.group_of(beside))
            .or_else(|| self.groups().into_iter().next());
        let target = match group {
            Some(group) if group.tabs.contains(&kind) => return self.show(&group, kind),
            Some(group) => InsertTarget::Tabs {
                node: group.node,
                ix: None,
                activate: true,
            },
            // No group to join: the tab makes one beside the empty root.
            None => InsertTarget::Split {
                node: self.tree.root().id(),
                placement: Placement::Right,
                size: None,
            },
        };
        self.tree.move_panel(kind.panel(), target);
        self.focus = Some(kind);
    }

    /// Closes `kind`; its group shows the tab to its right, or its last.
    /// A group that loses its last tab goes, and what was beside it takes
    /// its room.
    fn close(&mut self, kind: Kind) {
        let groups = self.groups();
        let Some(place) = groups.iter().position(|group| group.tabs.contains(&kind)) else {
            return;
        };
        self.tree.remove_panel(kind.slug());
        self.settle_focus(Some(place));
    }

    fn cycle(&mut self, direction: Direction) {
        let Some(group) = self.focus.and_then(|focus| self.group_of(focus)) else {
            return;
        };
        let count = group.tabs.len();
        let next = match direction {
            Direction::Forward => (group.shown + 1) % count,
            Direction::Backward => (group.shown + count - 1) % count,
        };
        self.show(&group, group.tabs[next]);
    }

    /// Takes the layout the dock area made. The focus goes with a tab that
    /// was dragged to another group, or to the tab a press brought up.
    fn arrange(&mut self, layout: &DockNode) {
        let before = self.groups();
        self.tree = PaneTree::from_node(layout, RootKind::Split);
        let after = self.groups();

        let home = |groups: &[Group], kind: Kind| {
            groups
                .iter()
                .find(|group| group.tabs.contains(&kind))
                .map(|group| group.node)
        };
        let moved = after
            .iter()
            .flat_map(|group| group.tabs.iter().copied())
            .find(|&kind| home(&before, kind) != home(&after, kind));
        let raised = after
            .iter()
            .filter_map(Group::shown)
            .find(|&kind| !before.iter().any(|group| group.shown() == Some(kind)));
        if let Some(kind) = moved.or(raised) {
            self.focus = Some(kind);
        }
        self.settle_focus(None);
    }

    /// Keeps the focus on a tab that shows: where it is while it does,
    /// else the tab its group shows, else that of the group now at place
    /// `near` among the groups (the last, past them), else the first
    /// group's.
    fn settle_focus(&mut self, near: Option<usize>) {
        let groups = self.groups();
        let focus = self.focus;
        if focus.is_some_and(|focus| groups.iter().any(|group| group.shown() == Some(focus))) {
            return;
        }
        let own = focus.and_then(|focus| groups.iter().find(|group| group.tabs.contains(&focus)));
        let near = near.and_then(|near| groups.get(near).or(groups.last()));
        self.focus = own.or(near).or(groups.first()).and_then(Group::shown);
    }
}

#[cfg(test)]
mod tests {
    use nsh_base::dock::InsertTarget;
    use nsh_core::element::Placement;
    use nsh_core::geometry::px;

    use super::{Direction, Kind, Message, State};
    use crate::model::ThreadId;
    use crate::model::folders::FileId;
    use crate::model::layout_text::{decode, encode};

    const L: Kind = Kind::Thread(ThreadId(1));
    const N: Kind = Kind::Thread(ThreadId(2));
    const Q: Kind = Kind::Thread(ThreadId(3));
    const S: Kind = Kind::Thread(ThreadId(4));
    const G: Kind = Kind::Settings;

    /// The workspace of a layout as the workspace file writes it.
    fn state(layout: &str) -> State {
        State::from_node(&decode(layout).unwrap())
    }

    fn text(state: &State) -> String {
        encode(&state.layout().center)
    }

    /// Applies `message`, checking that it asks to be saved exactly when
    /// the layout changed.
    fn apply(state: &mut State, message: Message) {
        let before = text(state);
        let outcome = state.update(message);
        assert_eq!(outcome.persist, before != text(state));
    }

    macro_rules! apply {
        ($state:ident; $($message:expr),+ $(,)?) => {
            $(
                let message = $message;
                apply(&mut $state, message);
            )+
        };
    }

    /// What the dock area reports when `kind` is dragged onto the group
    /// of `onto`: into it, or to a new group on its `side`.
    fn dragged(state: &State, kind: Kind, onto: Kind, side: Option<Placement>) -> Message {
        let mut tree = state.tree.clone();
        let node = tree.find_panel_node(onto.slug()).unwrap();
        let target = match side {
            Some(placement) => InsertTarget::Split {
                node,
                placement,
                size: None,
            },
            None => InsertTarget::Tabs {
                node,
                ix: None,
                activate: true,
            },
        };
        tree.move_panel(kind.panel(), target);
        Message::Arranged(tree.to_node())
    }

    /// What the dock area reports when the tab of `kind` is pressed.
    fn pressed(state: &State, kind: Kind) -> Message {
        let mut tree = state.tree.clone();
        let group = state.group_of(kind).unwrap();
        let index = group.tabs.iter().position(|&tab| tab == kind).unwrap();
        tree.set_active(group.node, index);
        Message::Arranged(tree.to_node())
    }

    #[test]
    fn one_group_opens_shows_closes_and_cycles_its_tabs() {
        let mut tabs = state("h(t(thread-1*))");
        assert_eq!(
            (text(&tabs).as_str(), tabs.focus()),
            ("h(t(thread-1*))", Some(L))
        );

        apply!(tabs; Message::Open(N), Message::Open(N), Message::Open(L), Message::Close(S));
        assert_eq!(
            (text(&tabs).as_str(), tabs.focus()),
            ("h(t(thread-1*,thread-2))", Some(L))
        );
        assert!(tabs.shows(L) && !tabs.shows(N) && !tabs.shows(S));

        // Closing the shown tab shows the one to its right, or the last.
        let mut tabs = state("h(t(thread-1,thread-2*,thread-4))");
        apply!(tabs; Message::Close(L));
        assert_eq!(tabs.focus(), Some(N));
        apply!(tabs; Message::Close(N));
        assert_eq!(tabs.focus(), Some(S));
        apply!(tabs; Message::Open(L), Message::CloseActive, Message::CloseActive);
        assert_eq!((text(&tabs).as_str(), tabs.focus()), ("h()", None));
        apply!(tabs; Message::CloseActive, Message::Cycle(Direction::Forward));
        apply!(tabs; Message::Open(G));
        assert_eq!(
            (text(&tabs).as_str(), tabs.focus()),
            ("h(t(settings*))", Some(G))
        );

        let mut tabs = state("h(t(thread-1*,thread-2,thread-4))");
        apply!(tabs; Message::Cycle(Direction::Backward));
        assert_eq!(tabs.focus(), Some(S));
        apply!(tabs; Message::Cycle(Direction::Forward));
        assert_eq!(tabs.focus(), Some(L));
    }

    #[test]
    fn a_tab_dragged_to_a_side_splits_its_group_and_takes_the_focus() {
        let mut tabs = state("h(t(thread-1*,thread-2,thread-3))");
        apply!(tabs; dragged(&tabs, N, L, Some(Placement::Right)));
        assert_eq!(text(&tabs), "h(t(thread-1*,thread-3),t(thread-2*))");
        assert_eq!(tabs.focus(), Some(N));
        assert!(tabs.shows(L) && tabs.shows(N));

        // Stacked under the group it is dropped at the bottom of.
        apply!(tabs; dragged(&tabs, Q, N, Some(Placement::Bottom)));
        assert_eq!(text(&tabs), "h(t(thread-1*),v(t(thread-2*),t(thread-3*)))");
        assert_eq!(tabs.focus(), Some(Q));

        // Dropped into a group, it leaves its own, which goes with its
        // last tab.
        apply!(tabs; dragged(&tabs, Q, L, None));
        assert_eq!(text(&tabs), "h(t(thread-1,thread-3*),t(thread-2*))");
        assert_eq!(tabs.focus(), Some(Q));
    }

    #[test]
    fn the_keyboard_and_new_tabs_go_to_the_focused_group() {
        let mut tabs = state("h(t(thread-1*,thread-3),t(thread-2*,thread-4))");
        assert_eq!(tabs.focus(), Some(L));

        // A press in another group focuses the tab it shows, and saves
        // nothing.
        apply!(tabs; Message::Focus(S));
        assert_eq!(tabs.focus(), Some(N));
        apply!(tabs; Message::Cycle(Direction::Forward));
        assert_eq!(
            text(&tabs),
            "h(t(thread-1*,thread-3),t(thread-2,thread-4*))"
        );
        apply!(tabs; Message::Open(G));
        assert_eq!(
            text(&tabs),
            "h(t(thread-1*,thread-3),t(thread-2,thread-4,settings*))"
        );

        // A tab open elsewhere is shown where it is.
        apply!(tabs; Message::Open(Q));
        assert_eq!(
            text(&tabs),
            "h(t(thread-1,thread-3*),t(thread-2,thread-4,settings*))"
        );
        assert_eq!(tabs.focus(), Some(Q));

        // A pressed tab takes the focus to its group.
        apply!(tabs; pressed(&tabs, N));
        assert_eq!(tabs.focus(), Some(N));
        apply!(tabs; Message::CloseActive);
        assert_eq!(tabs.focus(), Some(S));
    }

    #[test]
    fn a_group_s_menu_opens_tabs_in_it_and_takes_them_from_other_groups() {
        let mut tabs = state("h(t(thread-1*),t(thread-2*),t(thread-3*))");
        apply!(tabs; Message::OpenBeside { kind: G, beside: N });
        assert_eq!(
            text(&tabs),
            "h(t(thread-1*),t(thread-2,settings*),t(thread-3*))"
        );
        assert_eq!(tabs.focus(), Some(G));

        // The only tab of another group: that group goes.
        apply!(tabs; Message::OpenBeside { kind: Q, beside: L });
        assert_eq!(
            text(&tabs),
            "h(t(thread-1,thread-3*),t(thread-2,settings*))"
        );
        assert_eq!(tabs.focus(), Some(Q));

        // Already in the group: shown there.
        apply!(tabs; Message::OpenBeside { kind: L, beside: Q });
        assert_eq!(
            text(&tabs),
            "h(t(thread-1*,thread-3),t(thread-2,settings*))"
        );
        assert_eq!(tabs.focus(), Some(L));
    }

    #[test]
    fn closing_a_group_s_last_tab_gives_its_room_and_the_focus_away() {
        let mut tabs = state("h(t(thread-1*):300,v(t(thread-2*),t(thread-3*)))");
        apply!(tabs; Message::Focus(Q), Message::CloseActive);
        assert_eq!(text(&tabs), "h(t(thread-1*):300,t(thread-2*))");
        assert_eq!(tabs.focus(), Some(N));

        // Closing a tab of a group without the focus leaves the focus. The
        // group left alone fills the region, whatever size it had.
        apply!(tabs; Message::Focus(L), Message::Close(N));
        assert_eq!(
            (text(&tabs).as_str(), tabs.focus()),
            ("h(t(thread-1*):300)", Some(L))
        );
    }

    #[test]
    fn a_resized_split_is_saved_and_keeps_the_focus() {
        let mut tabs = state("h(t(thread-1*),t(thread-2*))");
        apply!(tabs; Message::Focus(N));
        let mut tree = tabs.tree.clone();
        let root = tree.root().id();
        tree.set_sizes(root, vec![Some(px(420.0)), Some(px(580.0))]);
        apply!(tabs; Message::Arranged(tree.to_node()));
        assert_eq!(text(&tabs), "h(t(thread-1*):420,t(thread-2*):580)");
        assert_eq!(tabs.focus(), Some(N));
    }

    #[test]
    fn a_slug_names_one_tab() {
        for kind in [
            L,
            Kind::Settings,
            Kind::Agents,
            Kind::File(FileId(1)),
            Kind::Usage,
            Kind::Capri,
        ] {
            assert_eq!(Kind::from_slug(&kind.slug()), Some(kind));
            assert_eq!(Kind::of(&kind.panel()), Some(kind));
        }
        for slug in ["", "thread-", "thread-x", "library"] {
            assert_eq!(Kind::from_slug(slug), None, "{slug}");
        }
    }

    #[test]
    fn tabs_given_back_join_the_focused_group_and_leave_what_shows() {
        let mut tabs = state("h(t(thread-1*),t(thread-2*))");
        apply!(tabs; Message::Focus(N));
        tabs.adopt([Q, G]);
        assert_eq!(
            text(&tabs),
            "h(t(thread-1*),t(thread-2*,thread-3,settings))"
        );
        assert_eq!(tabs.focus(), Some(N));

        let mut empty = State::default();
        empty.adopt([Q, G]);
        assert_eq!(text(&empty), "h(t(thread-3*,settings))");
        assert_eq!(empty.focus(), Some(Q));
    }

    #[test]
    fn tabs_of_what_is_gone_are_dropped() {
        let mut tabs = state("h(t(thread-1,thread-2*),t(thread-3*,settings))");
        tabs.retain(|kind| kind != N && kind != Q);
        assert_eq!(text(&tabs), "h(t(thread-1*),t(settings*))");
        assert_eq!(tabs.focus(), Some(L));
    }
}
