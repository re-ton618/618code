//! The bar under the workspace, for a glance at all that goes on: how many
//! threads run, then of the one used last in this window what it is, where
//! it works, with the way to an editor and to the terminals and what runs the
//! project's command, and whom it handed work to, then what every thread at
//! work does, whether the microphone is open out of sight or what Capri does,
//! what the one used last took so far, and at the end the usage limits. What
//! a message is written with is in the thread's own tab.
//!
//! That is the order at first: the user chooses in Settings which of them
//! there are and where ([`crate::model::bar`]). One that is hidden is not
//! made, and nothing is looked up for it.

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
use super::terminals::over_bar;
use super::{DEFAULT_SIZE, Here, WINDOW_PADDING, here};
use crate::model::bar::{Bar, Item};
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
/// From this width of the bar on there is room for what the thread changed,
/// whatever else it has.
const CHANGES_FROM: f32 = 900.0;

/// Where a cell is: before the threads at work, which take the room that is
/// left, or after them.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Leading,
    Trailing,
}

impl Side {
    /// `cell` with the line between it and what is towards the middle.
    fn edge<T: Styled>(self, cell: T) -> T {
        match self {
            Self::Leading => cell.border_r_1(),
            Self::Trailing => cell.border_l_1(),
        }
        .border_color(move || theme().border)
    }
}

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
    changes: bool,
}

/// What there is to have a cell for: what the user has in the bar, of which
/// some are there only now and then.
#[derive(Debug, Clone, Copy)]
struct There {
    counts: bool,
    thread: bool,
    folder: bool,
    editor: bool,
    terminal: bool,
    /// Whether the folder has a command to run; none without a folder.
    run: Option<bool>,
    subagents: bool,
    at_work: bool,
    /// The microphone is open out of sight, or Capri does something.
    microphone: bool,
    changes: bool,
    context: bool,
    usage: bool,
    /// The user hid something, which made room for the rest.
    fewer: bool,
}

impl Cells {
    /// Of a bar `width` wide inside its line, which has what `there` says to
    /// tell of, in any order. The current thread's cell is to be `lined_up`
    /// wide where that ends it with the sidebar.
    ///
    /// As the bar gets narrow, first the usage loses its words, then the
    /// subagents do, then the folder and the current thread's cell get
    /// smaller, and at its least the folder goes, which that cell's tooltip
    /// has too, and last the editor and, in the least window of all, the run
    /// button. The way to the terminals stays: nothing else tells of one, and
    /// what runs is among them. So does the microphone's, for which the
    /// narrowest bar takes from the threads at work: it is there for a
    /// moment. The changed lines go at a width of their own; where the user hid
    /// something they stay wherever there is room.
    fn of(width: f32, lined_up: Option<f32>, there: There) -> Self {
        let part = |there, width| if there { width } else { 0.0 };
        let wanted = lined_up.map_or(THREAD_WIDTH, |to| to.clamp(LEAST_THREAD, MOST_THREAD));
        let wanted = part(there.thread, wanted);
        let least_thread = part(there.thread, LEAST_THREAD);
        let handed = |spoken| part(there.subagents, subagents::width(spoken));
        let changes = part(width >= CHANGES_FROM, figures::CHANGES_WIDTH);
        let middle = if there.at_work {
            // With what the figures would take of it.
            (width * MIDDLE_SHARE).clamp(LEAST_MIDDLE, ENOUGH_MIDDLE)
                - part(!there.changes, changes)
                - part(!there.context, figures::CONTEXT_WIDTH)
        } else {
            part(there.changes, changes) + part(there.context, figures::CONTEXT_WIDTH)
        };
        // Less with each cell that takes its part.
        let mut left = width
            - part(there.counts, overview::WIDTH)
            - middle
            - part(there.usage, BAR_CELL_WIDTH)
            - part(there.terminal, terminals::WIDTH)
            - part(there.microphone, BAR_CELL_WIDTH);
        let needs = run::width(true);
        let mut run = there.run == Some(true) && left - needs - handed(false) >= least_thread;
        left -= part(run, needs);
        let editor = there.editor && left - editor::WIDTH - handed(false) >= least_thread;
        left -= part(editor, editor::WIDTH);
        let whole = part(there.folder, INFO_WIDTH);
        let spoken = left - whole - handed(true) >= wanted.min(THREAD_WIDTH);
        left -= handed(spoken);
        let folder = if !there.folder {
            None
        } else if left - INFO_WIDTH >= wanted.min(THREAD_WIDTH) {
            Some(INFO_WIDTH)
        } else {
            // Not where the thread's cell would end before the sidebar.
            let least = lined_up.map_or(least_thread, |_| wanted.min(THREAD_WIDTH));
            Some(NARROW_FOLDER).filter(|narrow| left - narrow >= least)
        };
        left -= folder.unwrap_or_default();
        let thread = wanted.min(left).max(least_thread);
        left -= thread;
        // Else what is to spare is the threads'.
        let to_spare = there.fewer && left >= figures::CHANGES_WIDTH;
        let changes = there.changes && (width >= CHANGES_FROM || to_spare);
        left -= part(changes && width < CHANGES_FROM, figures::CHANGES_WIDTH);
        // One that only asks for a command takes what is to spare.
        if there.run == Some(false) && left >= run::width(false) {
            run = true;
            left -= run::width(false);
        }
        // What the folder leaves as it goes is the threads'.
        let whole = !there.folder || folder == Some(INFO_WIDTH);
        Self {
            folder,
            thread,
            editor,
            run,
            spoken,
            changes,
            usage: there.usage && whole && left >= usage::WIDTH - BAR_CELL_WIDTH,
        }
    }
}

/// How wide the current thread's cell is where it ends `sidebar` from the
/// bar's start, as the sidebar does. Only the counts may be before it: the
/// others come and go, and it would with them.
fn lined_up(bar: &Bar, sidebar: f32) -> Option<f32> {
    let mut placed = bar.placed();
    match (placed.next()?, placed.next()?) {
        (Item::Thread, _) => Some(sidebar),
        (Item::Counts, Item::Thread) => Some(sidebar - overview::WIDTH),
        _ => None,
    }
}

/// The bar.
pub(super) fn bottom_bar() -> impl IntoElement {
    let bar = here().store.select(|model| model.settings.bar);
    // Inside its line.
    let width = signal(DEFAULT_SIZE.0 as f32 - 2.0 * INSET);
    view()
        .h(px(BAR_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::Group)
        .label("Bottom bar")
        .on_layout(move |frame: &Bounds<Points>| {
            width.set(frame.size.width.0 - 2.0 * CHROME_BORDER_WIDTH);
        })
        .child(dynamic(move || {
            let bar = bar.get();
            untracked(|| items(bar, width).into_element())
        }))
}

/// The cells of `bar` in their order, in a bar `width` wide.
fn items(bar: Bar, width: Signal<f32>) -> View {
    let here = here();
    let Here { store, window } = here;
    let current = here.current();
    let sidebar = store.select(move |model| {
        let sidebar = model.windows.get(window)?.sidebar;
        sidebar.is_shown().then_some(sidebar)
    });
    let can_edit = of_shown(bar, Item::Editor, move |model| {
        editors::in_use(model).is_some() && select::current(model, window).is_some()
    });
    let handed = of_shown(bar, Item::Subagents, move |model| {
        handed(model, select::current(model, window))
    });
    let hands_on = computed(move || handed.get().0 > 0);
    // Nothing else tells why one did not start.
    let offered = store.select(move |model| {
        if bar.shows(Item::Terminals) {
            open::overview(model, window, false).is_some()
        } else {
            open::trouble(model).is_some()
        }
    });
    let runs = of_shown(bar, Item::Run, move |model| {
        open::run::button(model, window)
    });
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
            counts: bar.shows(Item::Counts),
            thread: bar.shows(Item::Thread),
            folder: bar.shows(Item::Folder),
            editor: can_edit.get(),
            terminal: offered.get(),
            run: has_command.get(),
            subagents: hands_on.get(),
            at_work: bar.shows(Item::AtWork),
            microphone: listens.get().is_some() || capri.get().is_some(),
            changes: bar.shows(Item::Changes),
            context: bar.shows(Item::Context),
            usage: bar.shows(Item::Usage),
            fewer: bar.items().any(|(_, shown)| !shown),
        };
        let lined_up = sidebar.and_then(|sidebar| lined_up(&bar, sidebar));
        Cells::of(width, lined_up, there)
    });
    let spoken = computed(move || cells.get().spoken);
    let run_shown = computed(move || cells.get().run);
    let editor_shown = computed(move || cells.get().editor);
    let folder_shown = computed(move || cells.get().folder.is_some() && current.get().is_some());
    let changes_fit = computed(move || cells.get().changes);
    let usage_fits = computed(move || cells.get().usage);

    let item = |side: Side, item: Item| match item {
        Item::Counts => overview::overview(side).into_element(),
        Item::Thread => {
            current_thread::current_thread(side, current, move || cells.get().thread).into_element()
        }
        Item::Folder => when(folder_shown, move || {
            let width = move || cells.get().folder.unwrap_or(INFO_WIDTH);
            folder(side, current, width)
        })
        .into_element(),
        Item::Editor => when(editor_shown, move || editor::editor(side, current)).into_element(),
        Item::Terminals => when(offered, move || {
            let says = move |model: &Model| open::overview(model, window, run_shown.get());
            terminals::terminals(side, store.select(says))
        })
        .into_element(),
        Item::Run => when(run_shown, move || run::run(side, runs)).into_element(),
        Item::Subagents => when(hands_on, move || {
            subagents::subagents(side, current, handed, spoken)
        })
        .into_element(),
        Item::AtWork if bar.shows(item) => {
            at_work::at_work(current, bar.shows(Item::Thread)).into_element()
        }
        Item::AtWork => view().flex_1().into_element(),
        Item::Microphone => view()
            .z_index(1)
            .h_full()
            .flex_shrink_0()
            .flex_row()
            .child(voice::listens(side, listens))
            .child(capri::capri(side, capri))
            .into_element(),
        Item::Changes => figures::changes(side, current, changes_fit).into_element(),
        Item::Context => figures::context(side, current).into_element(),
        Item::Usage => usage::usage_cell(side, current, usage_fits).into_element(),
    };
    let mut side = Side::Leading;
    let mut all = Vec::new();
    for (of, shown) in bar.items() {
        if of == Item::AtWork {
            all.push(item(side, of));
            side = Side::Trailing;
        } else if shown || of == Item::Terminals {
            all.push(item(side, of));
        }
    }
    view()
        .flex_1()
        .w_full()
        .flex_row()
        .children(all)
        .child(over_bar())
}

/// What `read` has for the cell of `item`; nothing, and nothing is read,
/// where that is hidden.
fn of_shown<T: PartialEq + Default + 'static>(
    bar: Bar,
    item: Item,
    read: impl Fn(&Model) -> T + 'static,
) -> Memo<T> {
    if bar.shows(item) {
        here().store.select(read)
    } else {
        computed(T::default)
    }
}

/// How many agents the current thread's own handed work to, and how many of
/// them work.
fn handed(model: &Model, current: Option<ThreadId>) -> (usize, usize) {
    current.map_or((0, 0), |thread| model::subagents::counts(model, thread))
}

/// The folder the current thread works in over the branch it is on.
fn folder(side: Side, current: Memo<Option<ThreadId>>, width: impl Fn() -> f32 + 'static) -> View {
    let Here { store, .. } = here();
    let says = store.select(move |model| {
        let thread = current.get();
        thread
            .map(|thread| select::works_in(model, thread))
            .unwrap_or_default()
    });
    let cell = side
        .edge(view())
        .h_full()
        .w(move || px(width()))
        .flex_shrink_0()
        .justify_center()
        .role(AccessibilityRole::Text)
        .label("Folder")
        .tooltip(hint(move || {
            says.with(|(over, under)| match under.as_str() {
                "" => over.clone(),
                _ => format!("{over} \u{b7} {under}").into(),
            })
        }));
    info(cell, says)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All that can be hidden is shown.
    const SHOWN: There = There {
        counts: true,
        thread: true,
        folder: true,
        editor: true,
        terminal: true,
        run: None,
        subagents: true,
        at_work: true,
        microphone: false,
        changes: true,
        context: true,
        usage: true,
        fewer: false,
    };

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
            ..SHOWN
        })
    }

    /// The same with any of the others hidden.
    fn any() -> impl Iterator<Item = There> {
        all().flat_map(|there| {
            (0..128).map(move |of| There {
                counts: of & 1 != 0,
                thread: of & 2 != 0,
                folder: of & 4 != 0,
                at_work: of & 8 != 0,
                changes: of & 16 != 0,
                context: of & 32 != 0,
                usage: of & 64 != 0,
                fewer: of != 127,
                ..there
            })
        })
    }

    fn part(there: bool, width: f32) -> f32 {
        if there { width } else { 0.0 }
    }

    /// What the threads at work, or the empty room in their place, have left.
    fn left(width: f32, there: There, cells: Cells) -> f32 {
        let usage = if cells.usage {
            usage::WIDTH
        } else {
            BAR_CELL_WIDTH
        };
        width
            - part(there.counts, overview::WIDTH)
            - cells.thread
            - cells.folder.unwrap_or_default()
            - part(cells.editor, editor::WIDTH)
            - part(there.terminal, terminals::WIDTH)
            - part(cells.run, run::width(there.run == Some(true)))
            - part(there.subagents, subagents::width(cells.spoken))
            - part(there.microphone, BAR_CELL_WIDTH)
            - part(cells.changes, figures::CHANGES_WIDTH)
            - part(there.context, figures::CONTEXT_WIDTH)
            - part(there.usage, usage)
    }

    #[test]
    fn the_threads_at_work_keep_their_part_of_a_bar_of_any_width() {
        // From the narrowest window to a wide one.
        for width in 542..2000 {
            let width = width as f32;
            for lined_up in [None, Some(107.0), Some(width * 0.33 - overview::WIDTH)] {
                for there in all() {
                    let cells = Cells::of(width, lined_up, there);
                    let figures = figures::CONTEXT_WIDTH
                        + part(width >= CHANGES_FROM, figures::CHANGES_WIDTH);
                    // But for the error of adding it up.
                    let least = (width * MIDDLE_SHARE).clamp(LEAST_MIDDLE, ENOUGH_MIDDLE) - 0.01;
                    // They give to it only once all else has.
                    let gives = there.microphone && cells.folder.is_none() && !cells.editor;
                    let least = least - figures - part(gives, BAR_CELL_WIDTH);
                    let left = left(width, there, cells);
                    assert!(left >= least, "{width} {lined_up:?} {there:?}");
                    // Words are given up before the folder is.
                    assert!(cells.folder.is_some() || !(cells.usage || cells.spoken));
                    let thread = cells.thread;
                    assert!(thread >= LEAST_THREAD, "{width} {lined_up:?} {there:?}");
                }
            }
        }
    }

    #[test]
    fn whatever_is_hidden_all_that_is_shown_fits_and_gives_way_in_the_same_order() {
        // Fewer widths, as there are thousands of sets: those at which one
        // gives way are not the same in any two.
        for width in (542..2000).step_by(29) {
            let width = width as f32;
            for lined_up in [None, Some(191.0), Some(width * 0.33)] {
                for there in any() {
                    let cells = Cells::of(width, lined_up, there);
                    let says = || format!("{width} {lined_up:?} {there:?} {cells:?}");
                    // A thread that works has its words, and the next a count.
                    let least = part(there.at_work, 110.0);
                    assert!(left(width, there, cells) >= least, "{}", says());
                    assert_eq!(cells.thread >= LEAST_THREAD, there.thread, "{}", says());
                    // Nothing is there that was hidden.
                    assert!(there.folder || cells.folder.is_none());
                    assert!(there.changes || !cells.changes);
                    assert!(there.usage || !cells.usage);
                    let words = !there.subagents || cells.spoken;
                    let whole = !there.folder || cells.folder == Some(INFO_WIDTH);
                    assert!(!cells.usage || words && whole, "{}", says());
                    assert!(!there.subagents || !cells.spoken || whole, "{}", says());
                    // The changed lines go only where there is no room.
                    let room = left(width, there, cells)
                        >= part(there.at_work, ENOUGH_MIDDLE) + figures::CHANGES_WIDTH + 0.01;
                    let gone = there.changes && !cells.changes;
                    assert!(!(there.fewer && gone && room), "{}", says());
                    let editor = !there.editor || cells.editor;
                    assert!(cells.folder.is_none() || editor, "{}", says());
                    let run = there.run != Some(true) || cells.run;
                    assert!(!there.editor || !cells.editor || run, "{}", says());
                }
            }
        }
    }

    #[test]
    fn the_leading_cells_end_where_the_sidebar_does() {
        // A whole window, and half a one with the sidebar at its least.
        for (width, sidebar) in [(1422.0, 250.0), (682.0, 191.0), (702.0, 191.0)] {
            let to = lined_up(&Bar::default(), sidebar);
            // An open microphone may take a few points of half a one, and the
            // run button beside the subagents.
            let takes =
                |there: &There| there.microphone || (there.run == Some(true) && there.subagents);
            for there in all().filter(|there| !takes(there)) {
                let thread = Cells::of(width, to, there).thread;
                assert_eq!(thread, sidebar - overview::WIDTH, "{width} {there:?}");
            }
        }
        // With the counts elsewhere it is wider, and elsewhere itself it has
        // nothing to line up with.
        let of = |order: &[&str], hidden: &[&str]| {
            let owned = |of: &[&str]| of.iter().map(|&of| of.to_owned()).collect::<Vec<_>>();
            lined_up(&Bar::kept(&owned(order), &owned(hidden)), 250.0)
        };
        assert_eq!(of(&[], &["counts"]), Some(250.0));
        assert_eq!(of(&["thread", "counts"], &[]), Some(250.0));
        assert_eq!(of(&["folder", "thread"], &["counts"]), None);
        assert_eq!(of(&["at-work", "thread"], &["at-work", "counts"]), None);
    }

    #[test]
    fn a_narrow_bar_gives_up_words_then_the_folder_then_the_editor() {
        let has = |width, subagents| {
            let there = There { subagents, ..SHOWN };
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
                run: Some(run),
                subagents,
                ..SHOWN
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
