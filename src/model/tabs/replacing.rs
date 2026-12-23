//! A tab that takes the place of another.

use nsh_base::dock::InsertTarget;

use super::{Kind, State};

impl State {
    /// Closes `old` and shows `new` where it was: the same group, which may
    /// have no other, and the same place in it.
    pub(super) fn replace(&mut self, old: Kind, new: Kind) {
        let Some(group) = self.group_of(old) else {
            return;
        };
        let target = InsertTarget::Tabs {
            node: group.node,
            ix: group.tabs.iter().position(|&tab| tab == old),
            activate: true,
        };
        self.tree.move_panel(new.panel(), target);
        self.tree.remove_panel(old.slug());
        self.focus = Some(new);
        self.settle_focus(None);
    }
}
