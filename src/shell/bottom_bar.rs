//! The bar under the workspace. It only tells: how many threads run, then of
//! the one used last in this window what it is, what runs it, where it
//! works, what it does and what that takes, and at the end the usage limits.
//! A thread is written to in its own tab.

mod activity;
mod current_thread;
mod overview;
mod usage;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::parts::{BAR_CELL_WIDTH, BAR_HEIGHT, INFO_WIDTH, info};
use super::{DEFAULT_SIZE, Here, WINDOW_PADDING, here};
use crate::model::{Model, ThreadId, select};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::hint;

/// From the window's edge to the inside of the bar.
const INSET: f32 = WINDOW_PADDING + CHROME_BORDER_WIDTH;
/// The least of the bar that what the thread does keeps, up to a width that
/// is enough.
const MIDDLE_SHARE: f32 = 0.42;
const ENOUGH_MIDDLE: f32 = 330.0;
/// The current thread's cell where nothing is to line up with it, and its
/// least and its most width where something is.
const THREAD_WIDTH: f32 = 168.0;
const LEAST_THREAD: f32 = 88.0;
const MOST_THREAD: f32 = 400.0;
/// Its least width for the cells of the model and the folder to be there.
const TOLD_FROM: f32 = 140.0;

/// Which cells the bar has room for, and how wide the current thread's is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cells {
    /// The model and the folder.
    told: bool,
    thread: f32,
}

impl Cells {
    /// Of a bar `width` wide inside its line, whose leading cells are to
    /// end `sidebar` from its start, where the sidebar shows. As the bar
    /// gets narrow, first the model and the folder go, which the thread's
    /// own tab has, then the current thread's cell gets smaller.
    fn of(width: f32, sidebar: Option<f32>) -> Self {
        let wanted = sidebar.map_or(THREAD_WIDTH, |to| {
            (to - overview::WIDTH).clamp(LEAST_THREAD, MOST_THREAD)
        });
        let middle = (width * MIDDLE_SHARE).min(ENOUGH_MIDDLE);
        let room = width - overview::WIDTH - BAR_CELL_WIDTH - middle;
        let beside = room - 2.0 * INFO_WIDTH;
        let told = beside >= wanted.min(TOLD_FROM);
        Self {
            told,
            thread: wanted.min(if told { beside } else { room }),
        }
    }
}

/// The bar. Leading cells own their right edge, trailing ones their left.
pub(super) fn bottom_bar() -> impl IntoElement {
    let here = here();
    let Here { store, window } = here;
    let current = here.current();
    let sidebar = store.select(move |model| {
        let sidebar = model.windows.get(window)?.sidebar;
        sidebar.is_shown().then_some(sidebar)
    });
    // Inside its line.
    let width = signal(DEFAULT_SIZE.0 as f32 - 2.0 * INSET);
    let cells = computed(move || {
        let width = width.get();
        // Where the sidebar ends, from the bar's own start: it begins where
        // the bar does.
        let sidebar = sidebar
            .get()
            .map(|sidebar| sidebar.width(width + 2.0 * INSET) - INSET);
        Cells::of(width, sidebar)
    });
    let told = computed(move || cells.get().told && current.get().is_some());

    view()
        .h(px(BAR_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
                .child(overview::overview())
                .child(current_thread::current_thread(current, move || {
                    cells.get().thread
                }))
                .child(when(told, move || {
                    view()
                        .h_full()
                        .flex_row()
                        .child(fact(current, "Model", select::runs_on))
                        .child(fact(current, "Folder", select::works_in))
                }))
                .child(activity::activity(current))
                .child(usage::usage_cell()),
        )
}

/// Two things of the current thread, one over the other, with their right
/// edge. It is no button: they are chosen in the thread's composer.
fn fact(
    current: Memo<Option<ThreadId>>,
    what: &'static str,
    read: fn(&Model, ThreadId) -> (SharedString, SharedString),
) -> View {
    let Here { store, .. } = here();
    let says = store.select(move |model| {
        let thread = current.get();
        thread.map(|thread| read(model, thread)).unwrap_or_default()
    });
    let cell = view()
        .h_full()
        .w(px(INFO_WIDTH))
        .flex_shrink_0()
        .justify_center()
        .border_r_1()
        .border_color(move || theme().border)
        .tooltip(hint(move || {
            says.with(|(over, under)| SharedString::from(format!("{what}: {over} \u{b7} {under}")))
        }));
    info(cell, says)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_thread_does_keeps_its_part_of_a_bar_of_any_width() {
        // From the narrowest window to a wide one.
        for width in 542..2000 {
            let width = width as f32;
            for sidebar in [None, Some(191.0), Some(width * 0.33)] {
                let cells = Cells::of(width, sidebar);
                let told = if cells.told { 2.0 * INFO_WIDTH } else { 0.0 };
                let left = width - overview::WIDTH - cells.thread - told - BAR_CELL_WIDTH;
                // But for the error of adding it up.
                let least = (width * MIDDLE_SHARE).min(ENOUGH_MIDDLE) - 0.01;
                assert!(left >= least, "{width} {sidebar:?}");
            }
        }
    }

    #[test]
    fn the_leading_cells_end_where_the_sidebar_does() {
        // A whole window, and half a one with the sidebar at its least.
        for (width, sidebar) in [(1422.0, 250.0), (682.0, 191.0), (702.0, 191.0)] {
            let thread = Cells::of(width, Some(sidebar)).thread;
            assert_eq!(thread, sidebar - overview::WIDTH, "{width}");
        }
    }

    #[test]
    fn a_narrow_bar_leaves_the_model_and_the_folder_to_the_tab() {
        assert!(Cells::of(1422.0, None).told);
        for width in [682.0, 542.0] {
            let cells = Cells::of(width, None);
            assert!(!cells.told && cells.thread >= LEAST_THREAD, "{width}");
        }
    }
}
