//! What the user put out of the way, at the end of the sidebar: the threads
//! that are snoozed, settled and archived, a shelf each, folded at first and
//! not there while nothing is on it. A row tells since when or until when,
//! and its cell at the end brings the thread back.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::{
    COUNT_TEXT_SIZE, HEADER_HEIGHT, LINE_SIZE, MARK_GAP, PADDING, ROW_HEIGHT, TITLE_SIZE,
    fold_cell, marks, waiting_count,
};
use crate::model::aside::{self, Message as AsideMessage, Shelf, times};
use crate::model::tabs::Kind;
use crate::model::{Message, Model, ThreadId, WindowId, select};
use crate::shell::parts::status_mark;
use crate::shell::thread_menu::thread_menu;
use crate::shell::{Here, here};
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{Icon, Tone, caption, chrome_button, hint, pressable, strip, subject_menu};

const RESTORE_ICON_SIZE: f32 = 11.0;

/// The shelves with something on them.
pub(in crate::shell) fn shelves(model: &Model, window: WindowId) -> Vec<Shelf> {
    let mut shelves = Shelf::ALL.to_vec();
    shelves.retain(|&shelf| aside::shelved(model, window, shelf).count > 0);
    shelves
}

pub(super) fn shelf(shelf: Shelf) -> View {
    let Here { store, window } = here();
    let on_it = store.select(move |model| aside::shelved(model, window, shelf));
    let folded = computed(move || on_it.with(|of| of.folded));
    let count = computed(move || on_it.with(|of| of.count));
    let waiting = computed(move || on_it.with(|of| of.waiting));
    let more = computed(move || on_it.with(|of| of.count - of.threads.len()));
    let press = move || store.dispatch(Message::Aside(AsideMessage::ShelfPressed(shelf)));
    let name = computed(move || SharedString::from(shelf.label()));
    let waits = when(
        move || waiting.get() > 0,
        move || waiting_count(waiting, || true),
    );
    let header = fold_cell(folded, name, press).child(waits).child(
        caption(
            move || SharedString::from(count.get().to_string()),
            COUNT_TEXT_SIZE,
        )
        .tabular_nums()
        .text_color(tokens::text_faint),
    );
    view()
        .w_full()
        .child(
            view()
                .w_full()
                .h(px(HEADER_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(header),
        )
        .child(each(
            move || on_it.with(|of| of.threads.clone()),
            |thread| *thread,
            move |thread, _| row(shelf, thread.get_untracked()),
        ))
        .child(when(
            move || more.get() > 0 && !folded.get(),
            move || {
                strip(move || {
                    SharedString::from(format!("{} more. The search finds them.", more.get()))
                })
                .border_b_1()
                .border_color(move || theme().border)
            },
        ))
}

/// A thread that is out of the way, and square to its row the cell that
/// brings it back. A press opens it, which leaves it where it is; but one that
/// is archived has no tab, so it is restored first.
fn row(shelf: Shelf, id: ThreadId) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let kind = Kind::Thread(id);
    let line = store.select(move |model| select::line(model, id));
    let title = move || line.with(|line| line.title.clone());
    let when = when_of(store, shelf, id);
    // The time first: a narrow sidebar cuts the end.
    let under = computed(move || {
        let project = line.with(|line| line.project.clone());
        SharedString::from(format!("{} \u{b7} {project}", when.get()))
    });
    let back = move || store.dispatch(Message::Aside(AsideMessage::BroughtBack(id)));
    let archived = shelf == Shelf::Archived;
    let focused = here.focused();
    let chosen = computed(move || focused.get() == Some(kind));

    let open = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    let open = pressable!(open, card)
        .selected(chosen)
        .accessibility_label(move || {
            let what = if archived { "Restore and open" } else { "Open" };
            SharedString::from(format!("{what} {}", title()))
        })
        .tooltip(hint(move || {
            let how = if archived {
                "\nPress to restore and open it"
            } else {
                ""
            };
            SharedString::from(format!("{}\n{}{how}", title(), under.get()))
        }))
        .on_press(move || {
            if archived {
                back();
            }
            here.show(kind);
        })
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(MARK_GAP))
                        .child(
                            text(title)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(TITLE_SIZE))
                                .number_of_lines(1)
                                .text_color(move || {
                                    if chosen.get() {
                                        theme().primary
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                        )
                        .children(marks(id))
                        .child(status_mark(move || line.with(|line| line.status))),
                )
                .child(
                    text(under)
                        .text_size(px(LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().muted_foreground),
                ),
        );
    let label = if archived { "Restore" } else { "Bring back" };
    let row = view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .child(open)
        .child(
            chrome_button(Icon::Restore, RESTORE_ICON_SIZE, label, Tone::Quiet, back)
                .tooltip(hint(label))
                .w(px(ROW_HEIGHT))
                .border_l_1()
                .border_color(move || theme().border),
        );
    subject_menu(row, thread_menu(here, id))
}

/// Until when it is snoozed or, of the others, how long it is there.
pub(in crate::shell) fn when_of(store: Store, shelf: Shelf, id: ThreadId) -> Memo<SharedString> {
    let clock = store.clock();
    if shelf == Shelf::Snoozed {
        let until = store.select(move |model| aside::snoozed_until(model, id));
        return computed(move || {
            clock.get();
            let until = until.get().map(|until| times::said(until, Store::epoch()));
            format!("until {}", until.unwrap_or_default()).into()
        });
    }
    let since = store.select(move |model| aside::since(model, id));
    let ago = store.ago(move || since.get());
    let what = shelf.label().to_lowercase();
    computed(move || match ago.get().as_str() {
        "now" => format!("{what} just now").into(),
        ago => format!("{what} {ago} ago").into(),
    })
}
