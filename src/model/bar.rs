//! What the bar under the workspace has, and in which order: a cell each of
//! [`Item::ALL`], as the user arranged them in Settings. One that is hidden
//! keeps its place among the others and is there again when it is shown.
//!
//! The threads at work take the room that the others leave, so they part the
//! cells at the left from those at the right. They do so while hidden, too.

use super::settings::Settings;
use super::{Effect, Outcome, Reach};

/// How many there are.
const COUNT: usize = Item::ALL.len();

/// A cell of the bar, or two that go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    /// How many threads run and wait.
    Counts,
    /// The thread used last in the window.
    Thread,
    Folder,
    Editor,
    Terminals,
    Run,
    Subagents,
    /// Every thread that works, in any window.
    AtWork,
    /// That it is open out of sight, or what Capri does.
    Microphone,
    Changes,
    Context,
    Usage,
}

impl Item {
    /// All of them, in the order they have at first. A new one goes where it
    /// belongs: who arranged them already gets it after the one before it.
    pub(crate) const ALL: [Self; 12] = [
        Self::Counts,
        Self::Thread,
        Self::Folder,
        Self::Editor,
        Self::Terminals,
        Self::Run,
        Self::Subagents,
        Self::AtWork,
        Self::Microphone,
        Self::Changes,
        Self::Context,
        Self::Usage,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Counts => "Running and waiting",
            Self::Thread => "Last used thread",
            Self::Folder => "Folder and branch",
            Self::Editor => "Open in editor",
            Self::Terminals => "Terminals",
            Self::Run => "Run",
            Self::Subagents => "Subagents",
            Self::AtWork => "Threads at work",
            Self::Microphone => "Microphone and Capri",
            Self::Changes => "Changed lines",
            Self::Context => "Context",
            Self::Usage => "Usage limits",
        }
    }

    /// What it is kept as.
    const fn slug(self) -> &'static str {
        match self {
            Self::Counts => "counts",
            Self::Thread => "thread",
            Self::Folder => "folder",
            Self::Editor => "editor",
            Self::Terminals => "terminals",
            Self::Run => "run",
            Self::Subagents => "subagents",
            Self::AtWork => "at-work",
            Self::Microphone => "microphone",
            Self::Changes => "changes",
            Self::Context => "context",
            Self::Usage => "usage",
        }
    }

    fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.slug() == slug)
    }

    /// Nothing listens unseen, so what tells of it cannot be hidden.
    pub(crate) const fn can_hide(self) -> bool {
        !matches!(self, Self::Microphone)
    }
}

/// The items in their order, and whether each is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bar([(Item, bool); COUNT]);

impl Default for Bar {
    fn default() -> Self {
        Self(Item::ALL.map(|item| (item, true)))
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Change {
    /// It is to be shown where it is hidden, and hidden where it is shown.
    Toggled(Item),
    /// It is to go a place earlier, or later, among those that have one.
    Moved { item: Item, earlier: bool },
    /// All is to be as it was at first.
    Reset,
}

impl Bar {
    pub(crate) fn shows(&self, item: Item) -> bool {
        self.0.contains(&(item, true))
    }

    pub(crate) fn items(&self) -> impl Iterator<Item = (Item, bool)> {
        self.0.into_iter()
    }

    /// Those that have a place in the bar, in their order: the shown ones,
    /// and in any case what parts the left from the right.
    pub(crate) fn placed(&self) -> impl Iterator<Item = Item> {
        self.0.into_iter().filter(has_place).map(|(item, _)| item)
    }

    /// As Settings lists them: those with a place first, then the rest.
    pub(crate) fn listed(&self) -> Vec<Item> {
        let hidden = self.0.iter().filter(|of| !has_place(of));
        self.placed().chain(hidden.map(|of| of.0)).collect()
    }

    /// Whether that changed anything.
    fn change(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            Change::Toggled(item) => {
                let of = self.0.iter_mut().find(|of| of.0 == item);
                if let Some((_, shown)) = of.filter(|_| item.can_hide()) {
                    *shown = !*shown;
                }
            }
            Change::Moved { item, earlier } => self.shift(item, earlier),
            Change::Reset => *self = Self::default(),
        }
        *self != before
    }

    /// Past the next one that has a place, as only that is seen to change.
    fn shift(&mut self, item: Item, earlier: bool) {
        let all = &mut self.0;
        let Some(at) = all.iter().position(|of| of.0 == item && has_place(of)) else {
            return;
        };
        if earlier {
            if let Some(to) = all[..at].iter().rposition(has_place) {
                all[to..=at].rotate_right(1);
            }
        } else if let Some(by) = all[at + 1..].iter().position(has_place) {
            all[at..=at + 1 + by].rotate_left(1);
        }
    }

    /// As it was kept: what this version does not know is passed over, and
    /// what was not known then is shown, where it belongs.
    pub(crate) fn kept(order: &[String], hidden: &[String]) -> Self {
        let mut items = Vec::with_capacity(COUNT);
        for item in order.iter().filter_map(|slug| Item::from_slug(slug)) {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        let mut before = None;
        for item in Item::ALL {
            if !items.contains(&item) {
                let after = items.iter().position(|of| Some(*of) == before);
                items.insert(after.map_or(0, |at| at + 1), item);
            }
            before = Some(item);
        }
        let shown = |item: Item| !item.can_hide() || !hidden.iter().any(|of| of == item.slug());
        Self(std::array::from_fn(|at| (items[at], shown(items[at]))))
    }

    /// Whether nothing of an order that was kept is passed over.
    pub(crate) fn knows(order: &[String]) -> bool {
        order.iter().all(|slug| Item::from_slug(slug).is_some())
    }

    /// The order and the hidden ones, to be kept.
    pub(crate) fn to_keep(self) -> (Vec<String>, Vec<String>) {
        let slugs = |of: &(Item, bool)| of.0.slug().to_owned();
        let hidden = self.0.iter().filter(|of| !of.1);
        (
            self.0.iter().map(slugs).collect(),
            hidden.map(slugs).collect(),
        )
    }
}

fn has_place(&(item, shown): &(Item, bool)) -> bool {
    shown || item == Item::AtWork
}

pub(super) fn update(settings: &mut Settings, change: Change) -> Outcome {
    let told = settings.bar.shows(Item::Usage);
    if !settings.bar.change(change) {
        return Reach::Nothing.into();
    }
    let mut effects = vec![Effect::SaveSettings];
    // Nobody asked while nobody was to be told.
    if !told && settings.bar.shows(Item::Usage) {
        effects.push(Effect::AskUsage);
    }
    effects.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(item: Item, earlier: bool) -> Change {
        Change::Moved { item, earlier }
    }

    fn placed(bar: Bar) -> Vec<Item> {
        bar.placed().collect()
    }

    fn slugs(items: &[&str]) -> Vec<String> {
        items.iter().map(|&item| item.to_owned()).collect()
    }

    #[test]
    fn an_item_moves_past_the_next_one_shown_and_not_past_the_ends() {
        let mut bar = Bar::default();
        assert!(bar.change(Change::Toggled(Item::Thread)));
        assert!(bar.change(moved(Item::Folder, true)));
        assert_eq!(placed(bar)[..3], [Item::Folder, Item::Counts, Item::Editor]);
        assert!(!bar.change(moved(Item::Folder, true)));
        assert!(!bar.change(moved(Item::Usage, false)));
        // One that is hidden has no place to move from.
        assert!(!bar.change(moved(Item::Thread, false)));
        assert!(bar.change(moved(Item::Folder, false)));
        assert_eq!(placed(bar)[..3], [Item::Counts, Item::Folder, Item::Editor]);
    }

    #[test]
    fn a_hidden_item_is_back_in_its_place() {
        let mut bar = Bar::default();
        for item in [Item::Terminals, Item::Run] {
            assert!(bar.change(Change::Toggled(item)));
        }
        let listed = bar.listed();
        assert_eq!(listed.len(), COUNT);
        assert_eq!(listed[COUNT - 2..], [Item::Terminals, Item::Run]);
        for item in [Item::Run, Item::Terminals] {
            assert!(bar.change(Change::Toggled(item)));
        }
        assert_eq!(bar, Bar::default());
        assert!(!bar.change(Change::Reset));
    }

    #[test]
    fn the_microphone_is_never_hidden_and_the_threads_at_work_keep_their_place() {
        let mut bar = Bar::default();
        assert!(!bar.change(Change::Toggled(Item::Microphone)));
        assert!(Bar::kept(&[], &slugs(&["microphone"])).shows(Item::Microphone));
        assert!(bar.change(Change::Toggled(Item::AtWork)));
        assert!(!bar.shows(Item::AtWork) && placed(bar).contains(&Item::AtWork));
        // What is beside them can still go from one side to the other.
        assert!(bar.change(moved(Item::AtWork, true)));
        assert_eq!(placed(bar)[6..8], [Item::AtWork, Item::Subagents]);
    }

    #[test]
    fn what_was_kept_is_the_same_again() {
        let mut bar = Bar::default();
        bar.change(moved(Item::Usage, true));
        bar.change(Change::Toggled(Item::Editor));
        bar.change(moved(Item::Counts, false));
        let (order, hidden) = bar.to_keep();
        assert_eq!(Bar::kept(&order, &hidden), bar);
        assert_eq!(Bar::kept(&[], &[]), Bar::default());
    }

    #[test]
    fn a_new_item_comes_in_at_its_place_and_an_unknown_one_is_passed_over() {
        // Kept without the run button, the counts and some more.
        let order = ["usage", "later", "terminals", "thread", "at-work", "usage"];
        let bar = Bar::kept(&slugs(&order), &slugs(&["later", "thread"]));
        use Item::*;
        let all = [
            Counts, Usage, Terminals, Run, Subagents, Thread, Folder, Editor, AtWork, Microphone,
            Changes, Context,
        ];
        assert_eq!(bar.0.map(|of| of.0), all);
        assert!(bar.shows(Run) && !bar.shows(Thread));
    }

    #[test]
    fn the_limits_are_asked_for_as_their_cell_is_shown_again() {
        let mut settings = Settings::default();
        let mut toggle = |item| update(&mut settings, Change::Toggled(item)).effects;
        assert_eq!(toggle(Item::Usage), [Effect::SaveSettings]);
        assert_eq!(toggle(Item::Run), [Effect::SaveSettings]);
        assert_eq!(
            toggle(Item::Usage),
            [Effect::SaveSettings, Effect::AskUsage]
        );
    }
}
