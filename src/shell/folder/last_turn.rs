//! What changed in the folder in the last turn of the window's current thread:
//! when that was, what one has to know to read it, and the files.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::changes::{files, sum};
use crate::model::folders::View as FileView;
use crate::model::last_turn::{self, Told};
use crate::model::windows::Since;
use crate::model::{ProjectId, ThreadId, select};
use crate::shell::{Here, here};
use crate::ui::{hint, strip};

pub(super) fn last_turn(project: ProjectId) -> View {
    let thread = here().current();
    view().flex_1().min_h(px(0.0)).child(dynamic(move || {
        let thread = thread.get()?;
        Some(untracked(|| of_thread(project, thread)))
    }))
}

fn of_thread(project: ProjectId, thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let told = store.select(move |model| last_turn::told(model, thread));
    let found = store.select(move |model| last_turn::status(model, thread));
    let trouble = computed(move || found.with(|found| found.clone()?.err()));
    let status = computed(move || found.get()?.ok());
    let title = store.select(move |model| select::line(model, thread).title);
    // It is there from the turn's beginning on, before anything was read.
    let nothing = computed(move || {
        let goes_on = told.with(|told| told.as_ref().is_some_and(|told| told.ended.is_none()));
        let is_empty = status.with(|of| of.as_ref().map(|of| of.files.is_empty()));
        match (trouble.with(Option::is_some), is_empty, goes_on) {
            (true, ..) | (_, Some(false), _) | (_, None, false) => None,
            (.., true) => Some("No changes seen so far."),
            (.., false) => Some("Nothing changed in this turn."),
        }
    });
    let when_it_was = move || {
        let of = |told: &Told| store.span(told.began, told.ended);
        told.with(|told| told.as_ref().map(of).unwrap_or_default())
    };
    let whose = move || {
        let title = title.get();
        SharedString::from(format!(
            "All that changed in the folder in this turn of \u{201c}{title}\u{201d}, whoever \
             changed it"
        ))
    };
    let notes = computed(move || told.with(|told| told.as_ref().map(|told| told.notes.clone())));
    let ruled = |says: SharedString| {
        strip(says)
            .border_b_1()
            .border_color(move || theme().border)
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(when(
            move || told.with(Option::is_some),
            move || sum("When the turn was", when_it_was, hint(whose), status),
        ))
        .child(dynamic(move || {
            let notes = notes.get().unwrap_or_default();
            notes.into_iter().map(ruled).collect::<Vec<_>>()
        }))
        .child(dynamic(move || Some(strip(trouble.get()?))))
        .child(dynamic(move || Some(strip(nothing.get()?))))
        .child(files(project, status, FileView::Turn(thread), Since::Turn))
}
