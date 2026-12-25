//! The middle of the bar: every thread that works or waits for the user, in
//! whichever tab or window it is, a cell each that shows it when pressed.
//! The current one comes first, without its title where the bar has a cell of
//! its own for that. Where there is no room for all, the last cell counts the rest.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::model::select::{self, ThreadLine};
use crate::model::tabs::Kind;
use crate::model::{ThreadId, chrome};
use crate::shell::parts::{BAR_CELL_WIDTH, doing_color, quiet_color, status_mark};
use crate::shell::{Here, here};
use crate::ui::{hint, pressable};

const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;
const TITLE_SIZE: f32 = 11.0;
const LINE_SIZE: f32 = 10.0;
/// The least a thread's cell takes.
const LEAST_CELL: f32 = 170.0;

/// How many of `threads` have a cell in a strip `width` wide; the others
/// are counted in one more.
fn fitting(threads: usize, width: f32) -> usize {
    if threads as f32 * LEAST_CELL <= width {
        return threads;
    }
    let cells = ((width - BAR_CELL_WIDTH) / LEAST_CELL) as usize;
    cells.clamp(1, threads.max(1))
}

/// The strip; whether the current thread is `named` in the bar besides.
pub(super) fn at_work(current: Memo<Option<ThreadId>>, named: bool) -> View {
    let here = here();
    let Here { store, .. } = here;
    let threads = store.select(move |model| chrome::at_work(model, current.get()));
    let width = signal(0.0);
    let fits = computed(move || fitting(threads.with(Vec::len), width.get()));
    let shown = computed(move || {
        let current = current.get();
        threads.with(|threads| {
            let shown = threads.iter().take(fits.get());
            shown
                .map(|&id| (id, named && Some(id) == current))
                .collect::<Vec<_>>()
        })
    });
    let left = computed(move || threads.with(Vec::len) - shown.with(Vec::len));
    let more = move || {
        let says = move || SharedString::from(format!("+{}", left.get()));
        let cell = button()
            .w(px(BAR_CELL_WIDTH))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .border_l_1()
            .border_color(move || theme().border);
        pressable!(cell, background)
            .accessibility_label("Show all agents")
            .tooltip(hint("Show all agents"))
            .on_press(move || here.show(Kind::Agents))
            .child(
                text(says)
                    .text_size(px(TITLE_SIZE))
                    .tabular_nums()
                    .text_color(move || theme().muted_foreground),
            )
    };
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .role(AccessibilityRole::List)
        .label("Agents at work")
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(each(
            shown,
            |shown| *shown,
            |shown, at| {
                let (id, is_named) = shown.get_untracked();
                cell(id, is_named, at)
            },
        ))
        .child(when(move || left.get() > 0, more))
}

/// What a thread does and for how long, under its title unless that `is_named`
/// elsewhere. The cell before the first has the line between them.
fn cell(id: ThreadId, is_named: bool, at: ReadSignal<usize>) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let of = move |read: fn(&ThreadLine) -> SharedString| move || line.with(read);
    let status = move || line.with(|line| line.status);
    let time = store.time_of(id);
    let doing = text(of(|line| line.doing.clone()))
        .number_of_lines(1)
        .text_color(move || doing_color(status()));
    let says = if is_named {
        view().child(doing.text_size(px(TITLE_SIZE)))
    } else {
        view()
            .child(
                text(of(|line| line.title.clone()))
                    .text_size(px(TITLE_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().foreground),
            )
            .child(doing.text_size(px(LINE_SIZE)))
    };
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .border_l(move || AbsoluteLength::from(px(if at.get() > 0 { 1.0 } else { 0.0 })))
        .border_color(move || theme().border);
    pressable!(cell, background)
        .accessibility_label(of(|line| format!("Show {}", line.title).into()))
        .tooltip(hint(of(|line| {
            format!("{} \u{b7} {}\n{}", line.title, line.project, line.doing).into()
        })))
        .on_press(move || here.show(Kind::Thread(id)))
        .child(status_mark(status))
        .child(says.flex_1().min_w(px(0.0)))
        .child(
            text(move || time.get())
                .flex_shrink_0()
                .text_size(px(LINE_SIZE))
                .number_of_lines(1)
                .tabular_nums()
                .text_color(move || quiet_color(status())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_that_do_not_fit_leave_room_to_count_them() {
        for (threads, width, cells) in [
            (0, 600.0, 0),
            (1, 90.0, 1),
            (3, 510.0, 3),
            (4, 510.0, 2),
            (9, 1_060.0, 6),
        ] {
            assert_eq!(fitting(threads, width), cells, "{threads} in {width}");
        }
    }
}
