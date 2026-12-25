//! The bar under the workspace, for a glance at all that goes on: how many
//! threads run, then of the one used last in this window what it is, where
//! it works, with the way to an editor and to the terminals and what runs the
//! project's command, and whom it handed work to, then what every thread at
//! work does, whether the microphone is open out of sight or what Capri does,
//! what the one used last took so far, and at the end the usage limits. What
//! a message is written with is in the thread's own tab.

mod at_work;
mod capri;
mod context;
mod current_thread;
mod editor;
mod figures;
mod overview;
mod run;
mod subagents;
mod terminals;
mod usage;
mod voice;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::parts::{BAR_CELL_WIDTH, BAR_HEIGHT, INFO_WIDTH, info};
use super::{DEFAULT_SIZE, Here, WINDOW_PADDING, here};
use crate::model::{self, Model, ThreadId, editors, select, terminals as open};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::hint;

/// From the window's edge to the inside of the bar.
const INSET: f32 = WINDOW_PADDING + CHROME_BORDER_WIDTH;
/// The least of the bar that the threads at work and the figures keep, up to
/// a width that is enough.
const MIDDLE_SHARE: f32 = 0.38;
/// Fits the current thread's cell with words in it, the count of the others
/// and the context.
const LEAST_MIDDLE: f32 = 247.0;
const ENOUGH_MIDDLE: f32 = 330.0;
/// The current thread's cell where nothing is to line up with it, and its
/// least and its most width where something is.
const THREAD_WIDTH: f32 = 168.0;
const LEAST_THREAD: f32 = 80.0;
const MOST_THREAD: f32 = 400.0;
/// The folder's cell where the bar is narrow.
const NARROW_FOLDER: f32 = 84.0;
/// From this width of the bar on there is room for what the thread changed.
const CHANGES_FROM: f32 = 900.0;

/// Which cells the bar has room for, and how wide the current thread's is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cells {
    /// None where there is no room.
    folder: Option<f32>,
    thread: f32,
    /// The editor's two.
    editor: bool,
    run: bool,
    /// Whether there is room for the subagents' cell in words; else it is
    /// an icon and a number.
    spoken: bool,
    /// The same for the usage's, which else is an icon.
    usage: bool,
}

/// What there is to have a cell for, besides what always has one.
#[derive(Debug, Clone, Copy)]
struct There {
    editor: bool,
    terminal: bool,
    /// Whether the folder has a command to run; none without a folder.
    run: Option<bool>,
    subagents: bool,
    /// The microphone is open out of sight, or Capri does something.
    microphone: bool,
}

impl Cells {
    /// Of a bar `width` wide inside its line, whose leading cells are to
    /// end `sidebar` from its start, where the sidebar shows, and which has
    /// what `there` says to tell of. As the bar gets narrow, first the usage
    /// loses its words, then the subagents do, then the folder and the
    /// current thread's cell get smaller, and at its least the folder goes,
    /// which that cell's tooltip has too, and last the editor and, in the
    /// least window of all, the run button. The way to the terminals stays:
    /// nothing else tells of one, and what runs is among them. So does the
    /// microphone's, for which the narrowest bar takes from the threads at
    /// work: it is there for a moment.
    fn of(width: f32, sidebar: Option<f32>, there: There) -> Self {
        let wanted = sidebar.map_or(THREAD_WIDTH, |to| {
            (to - overview::WIDTH).clamp(LEAST_THREAD, MOST_THREAD)
        });
        let handed = |spoken| {
            if there.subagents {
                subagents::width(spoken)
            } else {
                0.0
            }
        };
        let middle = (width * MIDDLE_SHARE).clamp(LEAST_MIDDLE, ENOUGH_MIDDLE);
        // Less with each cell that takes its part.
        let mut left = width - overview::WIDTH - middle - BAR_CELL_WIDTH;
        if there.terminal {
            left -= terminals::WIDTH;
        }
        if there.microphone {
            left -= BAR_CELL_WIDTH;
        }
        let needs = run::width(true);
        let mut run = there.run == Some(true) && left - needs - handed(false) >= LEAST_THREAD;
        if run {
            left -= needs;
        }
        let editor = there.editor && left - editor::WIDTH - handed(false) >= LEAST_THREAD;
        if editor {
            left -= editor::WIDTH;
        }
        let spoken = left - INFO_WIDTH - handed(true) >= wanted.min(THREAD_WIDTH);
        left -= handed(spoken);
        let folder = if left - INFO_WIDTH >= wanted.min(THREAD_WIDTH) {
            Some(INFO_WIDTH)
        } else {
            // Not where the thread's cell would end before the sidebar.
            let least = sidebar.map_or(LEAST_THREAD, |_| wanted.min(THREAD_WIDTH));
            Some(NARROW_FOLDER).filter(|narrow| left - narrow >= least)
        };
        left -= folder.unwrap_or_default();
        let thread = wanted.min(left).max(LEAST_THREAD);
        left -= thread;
        // One that only asks for a command takes what is to spare.
        if there.run == Some(false) && left >= run::width(false) {
            run = true;
            left -= run::width(false);
        }
        Self {
            folder,
            thread,
            editor,
            run,
            spoken,
            // What the folder leaves as it goes is the threads'.
            usage: folder == Some(INFO_WIDTH) && left >= usage::WIDTH - BAR_CELL_WIDTH,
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
    let can_edit = store.select(move |model| {
        let there = editors::in_use(model).is_some();
        there && current.get().is_some()
    });
    // Inside its line.
    let width = signal(DEFAULT_SIZE.0 as f32 - 2.0 * INSET);
    let handed = store.select(move |model| handed(model, current.get()));
    let hands_on = computed(move || handed.get().0 > 0);
    let offered = store.select(move |model| open::overview(model, window, false).is_some());
    let runs = store.select(move |model| open::run::button(model, window));
    let has_command = computed(move || runs.with(|run| run.as_ref().map(|run| run.says.is_some())));
    let listens = voice::unseen();
    // In the same place: a thread's open microphone comes first.
    let phase = store.select(model::capri::phase);
    let capri = computed(move || phase.get().filter(|_| listens.get().is_none()));
    let cells = computed(move || {
        let width = width.get();
        // Where the sidebar ends, from the bar's own start: it begins where
        // the bar does.
        let sidebar = sidebar
            .get()
            .map(|sidebar| sidebar.width(width + 2.0 * INSET) - INSET);
        let there = There {
            editor: can_edit.get(),
            terminal: offered.get(),
            run: has_command.get(),
            subagents: hands_on.get(),
            microphone: listens.get().is_some() || capri.get().is_some(),
        };
        Cells::of(width, sidebar, there)
    });
    let spoken = computed(move || cells.get().spoken);
    let run_shown = computed(move || cells.get().run);
    let running = store.select(move |model| open::overview(model, window, run_shown.get()));
    let editor_shown = computed(move || cells.get().editor);
    let folder_shown = computed(move || cells.get().folder.is_some() && current.get().is_some());
    let changes_fit = computed(move || width.get() >= CHANGES_FROM);
    let usage_fits = computed(move || cells.get().usage);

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
                .child(when(folder_shown, move || {
                    folder(current, move || cells.get().folder.unwrap_or(INFO_WIDTH))
                }))
                .child(when(editor_shown, move || editor::editor(current)))
                .child(when(offered, move || terminals::terminals(running)))
                .child(when(run_shown, move || run::run(runs)))
                .child(when(hands_on, move || {
                    subagents::subagents(current, handed, spoken)
                }))
                .child(at_work::at_work(current))
                .child(voice::listens(listens))
                .child(capri::capri(capri))
                .child(figures::figures(current, changes_fit))
                .child(usage::usage_cell(current, usage_fits)),
        )
}

/// How many agents the current thread's own handed work to, and how many of
/// them work.
fn handed(model: &Model, current: Option<ThreadId>) -> (usize, usize) {
    current.map_or((0, 0), |thread| model::subagents::counts(model, thread))
}

/// The folder the current thread works in over the branch it is on, with
/// their right edge.
fn folder(current: Memo<Option<ThreadId>>, width: impl Fn() -> f32 + 'static) -> View {
    let Here { store, .. } = here();
    let says = store.select(move |model| {
        let thread = current.get();
        thread
            .map(|thread| select::works_in(model, thread))
            .unwrap_or_default()
    });
    let cell = view()
        .h_full()
        .w(move || px(width()))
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

    /// With an editor or not, terminals or not, subagents or not, the
    /// microphone or not, and no folder, one without a command and one with.
    fn all() -> impl Iterator<Item = There> {
        let runs = [None, Some(false), Some(true)];
        (0..48).map(move |of| There {
            editor: of & 1 != 0,
            terminal: of & 2 != 0,
            subagents: of & 4 != 0,
            microphone: of & 8 != 0,
            run: runs[of / 16],
        })
    }

    #[test]
    fn the_threads_at_work_keep_their_part_of_a_bar_of_any_width() {
        // From the narrowest window to a wide one.
        for width in 542..2000 {
            let width = width as f32;
            for sidebar in [None, Some(191.0), Some(width * 0.33)] {
                for there in all() {
                    let cells = Cells::of(width, sidebar, there);
                    let part = |there, width| if there { width } else { 0.0 };
                    let leading = overview::WIDTH
                        + cells.thread
                        + cells.folder.unwrap_or_default()
                        + part(cells.editor, editor::WIDTH)
                        + part(there.terminal, terminals::WIDTH)
                        + part(cells.run, run::width(there.run == Some(true)))
                        + part(there.subagents, subagents::width(cells.spoken))
                        + part(there.microphone, BAR_CELL_WIDTH);
                    let usage = if cells.usage {
                        usage::WIDTH
                    } else {
                        BAR_CELL_WIDTH
                    };
                    // But for the error of adding it up.
                    let least = (width * MIDDLE_SHARE).clamp(LEAST_MIDDLE, ENOUGH_MIDDLE) - 0.01;
                    let left = width - leading - usage;
                    // They give to it only once all else has.
                    let gives = there.microphone && cells.folder.is_none() && !cells.editor;
                    let least = least - part(gives, BAR_CELL_WIDTH);
                    assert!(left >= least, "{width} {sidebar:?} {there:?}");
                    // Words are given up before the folder is.
                    assert!(cells.folder.is_some() || !(cells.usage || cells.spoken));
                    let thread = cells.thread;
                    assert!(thread >= LEAST_THREAD, "{width} {sidebar:?} {there:?}");
                }
            }
        }
    }

    #[test]
    fn the_leading_cells_end_where_the_sidebar_does() {
        // A whole window, and half a one with the sidebar at its least.
        for (width, sidebar) in [(1422.0, 250.0), (682.0, 191.0), (702.0, 191.0)] {
            // An open microphone may take a few points of half a one, and the
            // run button beside the subagents.
            let takes =
                |there: &There| there.microphone || (there.run == Some(true) && there.subagents);
            for there in all().filter(|there| !takes(there)) {
                let thread = Cells::of(width, Some(sidebar), there).thread;
                assert_eq!(thread, sidebar - overview::WIDTH, "{width} {there:?}");
            }
        }
    }

    #[test]
    fn a_narrow_bar_gives_up_words_then_the_folder_then_the_editor() {
        let has = |width, subagents| {
            let there = There {
                editor: true,
                terminal: true,
                run: None,
                subagents,
                microphone: false,
            };
            let cells = Cells::of(width, None, there);
            (cells.usage, cells.spoken, cells.folder, cells.editor)
        };
        // A whole window, half a one and the narrowest.
        assert_eq!(has(1422.0, true), (true, true, Some(INFO_WIDTH), true));
        assert_eq!(has(682.0, true), (false, false, None, true));
        assert_eq!(has(542.0, true), (false, false, None, false));
        // Without subagents there is room for one cell more.
        let without = |width| {
            let (_, _, folder, editor) = has(width, false);
            (folder, editor)
        };
        assert_eq!(without(682.0), (Some(NARROW_FOLDER), true));
        assert_eq!(without(600.0), (None, true));
        assert_eq!(without(542.0), (None, false));
    }

    #[test]
    fn a_command_has_its_cell_in_all_but_the_least_window_and_none_asks_only_where_there_is_room() {
        let has = |width, run, subagents| {
            let there = There {
                editor: true,
                terminal: true,
                run: Some(run),
                subagents,
                microphone: false,
            };
            let cells = Cells::of(width, None, there);
            // Without a command nothing else gives way to it.
            if !run {
                let without = Cells::of(width, None, There { run: None, ..there });
                assert_eq!(
                    (cells.folder, cells.thread),
                    (without.folder, without.thread)
                );
                assert_eq!(
                    (cells.editor, cells.spoken),
                    (without.editor, without.spoken)
                );
            }
            cells.run
        };
        assert!(has(1422.0, true, true) && has(682.0, true, true));
        assert!(has(542.0, true, false) && !has(542.0, true, true));
        assert!(has(1422.0, false, true) && !has(682.0, false, false));
    }
}
