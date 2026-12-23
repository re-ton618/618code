//! The bar under the workspace, for a glance at all that goes on: how many
//! threads run, then of the one used last in this window what it is, where
//! it works and whom it handed work to, then what every thread at work does,
//! what the one used last took so far, and at the end the usage limits. What
//! a message is written with is in the thread's own tab.

mod at_work;
mod current_thread;
mod figures;
mod overview;
mod subagents;
mod usage;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::parts::{BAR_CELL_WIDTH, BAR_HEIGHT, INFO_WIDTH, info};
use super::{DEFAULT_SIZE, Here, WINDOW_PADDING, here};
use crate::model::{self, Model, ThreadId, select};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::hint;

/// From the window's edge to the inside of the bar.
const INSET: f32 = WINDOW_PADDING + CHROME_BORDER_WIDTH;
/// The least of the bar that the threads at work and the figures keep, up to
/// a width that is enough.
const MIDDLE_SHARE: f32 = 0.42;
const ENOUGH_MIDDLE: f32 = 330.0;
/// The current thread's cell where nothing is to line up with it, and its
/// least and its most width where something is.
const THREAD_WIDTH: f32 = 168.0;
const LEAST_THREAD: f32 = 88.0;
const MOST_THREAD: f32 = 400.0;
/// From this width of the bar on there is room for what the thread changed.
const CHANGES_FROM: f32 = 900.0;

/// Which cells the bar has room for, and how wide the current thread's is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cells {
    folder: bool,
    thread: f32,
    /// Whether there is room for the subagents' cell in words; else it is
    /// an icon and a number.
    spoken: bool,
}

impl Cells {
    /// Of a bar `width` wide inside its line, whose leading cells are to
    /// end `sidebar` from its start, where the sidebar shows, and which
    /// tells of `subagents` or not. As the bar gets narrow, first those lose
    /// their words, then the current thread's cell gets smaller, and at its
    /// least the folder goes, which that cell's tooltip has too.
    fn of(width: f32, sidebar: Option<f32>, subagents: bool) -> Self {
        let wanted = sidebar.map_or(THREAD_WIDTH, |to| {
            (to - overview::WIDTH).clamp(LEAST_THREAD, MOST_THREAD)
        });
        let middle = (width * MIDDLE_SHARE).min(ENOUGH_MIDDLE);
        let room = width - overview::WIDTH - BAR_CELL_WIDTH - middle;
        let spoken = room - INFO_WIDTH - subagents::width(true) >= wanted.min(THREAD_WIDTH);
        let room = if subagents {
            room - subagents::width(spoken)
        } else {
            room
        };
        let beside = room - INFO_WIDTH;
        let folder = beside >= LEAST_THREAD;
        Self {
            folder,
            thread: wanted.min(if folder { beside } else { room }),
            spoken,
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
    let handed = store.select(move |model| handed(model, current.get()));
    let hands_on = computed(move || handed.get().0 > 0);
    let cells = computed(move || {
        let width = width.get();
        // Where the sidebar ends, from the bar's own start: it begins where
        // the bar does.
        let sidebar = sidebar
            .get()
            .map(|sidebar| sidebar.width(width + 2.0 * INSET) - INSET);
        Cells::of(width, sidebar, hands_on.get())
    });
    let spoken = computed(move || cells.get().spoken);
    let folder_shown = computed(move || cells.get().folder && current.get().is_some());
    let changes_fit = computed(move || width.get() >= CHANGES_FROM);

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
                .child(when(folder_shown, move || folder(current)))
                .child(when(hands_on, move || {
                    subagents::subagents(current, handed, spoken)
                }))
                .child(at_work::at_work(current))
                .child(figures::figures(current, changes_fit))
                .child(usage::usage_cell()),
        )
}

/// How many agents the current thread's own handed work to, and how many of
/// them work.
fn handed(model: &Model, current: Option<ThreadId>) -> (usize, usize) {
    current.map_or((0, 0), |thread| model::subagents::counts(model, thread))
}

/// The folder the current thread works in over the branch it is on, with
/// their right edge.
fn folder(current: Memo<Option<ThreadId>>) -> View {
    let Here { store, .. } = here();
    let says = store.select(move |model| {
        let thread = current.get();
        thread
            .map(|thread| select::works_in(model, thread))
            .unwrap_or_default()
    });
    let cell = view()
        .h_full()
        .w(px(INFO_WIDTH))
        .flex_shrink_0()
        .justify_center()
        .border_r_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::Text)
        .label("Folder")
        .tooltip(hint(move || {
            says.with(|(over, under)| SharedString::from(format!("{over} \u{b7} {under}")))
        }));
    info(cell, says)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_threads_at_work_keep_their_part_of_a_bar_of_any_width() {
        // From the narrowest window to a wide one.
        for width in 542..2000 {
            let width = width as f32;
            for sidebar in [None, Some(191.0), Some(width * 0.33)] {
                for some in [false, true] {
                    let cells = Cells::of(width, sidebar, some);
                    let folder = if cells.folder { INFO_WIDTH } else { 0.0 };
                    let handed = if some {
                        subagents::width(cells.spoken)
                    } else {
                        0.0
                    };
                    let leading = overview::WIDTH + cells.thread + folder + handed;
                    // But for the error of adding it up.
                    let least = (width * MIDDLE_SHARE).min(ENOUGH_MIDDLE) - 0.01;
                    let left = width - leading - BAR_CELL_WIDTH;
                    assert!(left >= least, "{width} {sidebar:?} {some}");
                    assert!(cells.thread >= LEAST_THREAD, "{width} {sidebar:?} {some}");
                }
            }
        }
    }

    #[test]
    fn the_leading_cells_end_where_the_sidebar_does() {
        // A whole window, and half a one with the sidebar at its least.
        for (width, sidebar) in [(1422.0, 250.0), (682.0, 191.0), (702.0, 191.0)] {
            let thread = Cells::of(width, Some(sidebar), false).thread;
            assert_eq!(thread, sidebar - overview::WIDTH, "{width}");
        }
    }

    #[test]
    fn half_a_screen_has_the_folder_and_the_narrowest_window_does_not() {
        for width in [1422.0, 682.0] {
            for some in [false, true] {
                assert!(Cells::of(width, None, some).folder, "{width} {some}");
            }
        }
        let cells = Cells::of(542.0, None, false);
        assert!(!cells.folder && cells.thread >= LEAST_THREAD);
    }
}
