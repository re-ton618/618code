//! A page over another, which stays as it is under it: the usage limits, and the
//! choice of a folder. Its cell at the left and the system's Back close it.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::bar::{bar, leading, title};
use super::{folder, under};
use crate::model::ThreadId;
use crate::shell::bottom_bar::usage;
use crate::ui::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    /// All limits of all accounts.
    Limits,
    /// A folder of the computer's for this thread.
    Folder(ThreadId),
}

/// The one of the screen, for every view on it: [`over`].
#[derive(Clone, Copy)]
pub(super) struct Over(Signal<Option<What>>);

/// Call it in a view's body.
pub(super) fn over() -> Over {
    use_context().expect("the phone's screen has one")
}

impl Over {
    pub(super) fn new() -> Self {
        Self(signal(None))
    }

    pub(super) fn open(self, what: What) {
        dismiss_keyboard();
        self.0.set(Some(what));
    }

    pub(super) fn close(self) {
        if self.0.with_untracked(Option::is_some) {
            dismiss_keyboard();
            self.0.set(None);
        }
    }

    pub(super) fn view(self) -> impl IntoElement {
        dynamic(move || {
            let what = self.0.get()?;
            Some(untracked(|| self.page(what)))
        })
    }

    fn page(self, what: What) -> View {
        on_back_press(move || {
            self.close();
            true
        });
        let (name, page) = match what {
            What::Limits => ("Usage limits", limits()),
            What::Folder(thread) => ("Another folder", folder::page(self, thread)),
        };
        view()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bg(move || theme().background)
            .pt(|| safe_area().top)
            .pl(|| safe_area().left)
            .pr(|| safe_area().right)
            .pb(|| px(under()))
            .child(
                bar()
                    .child(leading(Icon::ChevronLeft, "Back", move || self.close()))
                    .child(title(name)),
            )
            .child(page)
    }
}

fn limits() -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(scroll().flex_1().min_h(px(0.0)).child(usage::limits()))
}
