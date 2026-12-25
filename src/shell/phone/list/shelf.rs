//! What the user put out of the way, at the end of the list: a shelf each for
//! what is snoozed, settled and archived, folded at first. A row tells since or
//! until when, and its cell at the end brings the thread back.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::header;
use super::row::{cell, first_line, frame, opens, second_line};
use crate::model::aside::{self, Message as AsideMessage, Shelf};
use crate::model::tabs::Kind;
use crate::model::{Message, ThreadId, select};
use crate::shell::phone::rows::note;
use crate::shell::sidebar::when_of;
use crate::shell::{Here, here};
use crate::ui::{Icon, Tone};

pub(super) fn shelf(shelf: Shelf) -> View {
    let Here { store, window } = here();
    let on_it = store.select(move |model| aside::shelved(model, window, shelf));
    let folded = computed(move || on_it.with(|of| of.folded));
    let waiting = computed(move || on_it.with(|of| of.waiting));
    let more = computed(move || on_it.with(|of| of.count - of.threads.len()));
    let name = computed(move || {
        let count = on_it.with(|of| of.count);
        SharedString::from(format!("{} \u{b7} {count}", shelf.label()))
    });
    let press = move || store.dispatch(Message::Aside(AsideMessage::ShelfPressed(shelf)));
    view()
        .w_full()
        .child(header(folded, name, Some(waiting), press))
        .child(each(
            move || on_it.with(|of| of.threads.clone()),
            |thread| *thread,
            move |thread, _| row(shelf, thread.get_untracked()),
        ))
        .child(when(
            move || more.get() > 0 && !folded.get(),
            move || {
                note(move || {
                    SharedString::from(format!("{} more. The search finds them.", more.get()))
                })
            },
        ))
}

/// A press opens it, which leaves it where it is; but one that is archived has
/// no page, so it is restored first.
fn row(shelf: Shelf, id: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let title = move || line.with(|line| line.title.clone());
    let status = computed(move || line.with(|line| line.status));
    let when = when_of(store, shelf, id);
    let under = computed(move || {
        let project = line.with(|line| line.project.clone());
        SharedString::from(format!("{} \u{b7} {project}", when.get()))
    });
    let back = move || store.dispatch(Message::Aside(AsideMessage::BroughtBack(id)));
    let archived = shelf == Shelf::Archived;
    let quiet = move || theme().muted_foreground;
    let open = opens(
        here,
        id,
        view()
            .child(first_line(id, text(title).text_color(quiet), status, None))
            .child(second_line(under).text_color(quiet)),
    )
    .accessibility_label(move || {
        let what = if archived { "Restore and open" } else { "Open" };
        SharedString::from(format!("{what} {}", title()))
    })
    .on_press(move || {
        if archived {
            back();
        }
        here.show(Kind::Thread(id));
    });
    let label = if archived { "Restore" } else { "Bring back" };
    frame()
        .child(open)
        .child(cell(Icon::Restore, label, Tone::Quiet, back))
}
