//! A usage limit as a row, which opens the page of all of them
//! ([`super::over`]). In a thread it is the one its model counts against, in the
//! words of the desktop's bar.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::menu;
use super::over::{What, over};
use super::rows::opens_in;
use crate::model::ThreadId;
use crate::model::chrome::{self, Limit, NEARLY_USED};
use crate::shell::bottom_bar::usage::words;
use crate::shell::{Here, here};
use crate::theme as tokens;

/// That of the thread's model; nothing where none counts.
pub(super) fn of_thread(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let clock = store.clock();
    let limit = store.select(move |model| chrome::limit_of(model, thread, clock.get()));
    when(
        move || limit.with(Option::is_some),
        move || row("Limit", limit),
    )
}

/// The tightest one of all.
pub(super) fn of_all() -> impl IntoElement {
    let Here { store, .. } = here();
    let clock = store.clock();
    row(
        "Usage limits",
        store.select(move |model| chrome::tightest_limit(model, clock.get())),
    )
}

fn row(name: &'static str, limit: Memo<Option<Limit>>) -> impl IntoElement {
    let clock = here().store.clock();
    let (sheet, over) = (menu::sheet(), over());
    let says = computed(move || {
        limit
            .with(|limit| {
                let limit = limit.as_ref()?;
                let [name, share, under] = words(limit, clock.get());
                Some(SharedString::from(format!("{name} {share} \u{b7} {under}")))
            })
            .unwrap_or_default()
    });
    let nearly = move || {
        let is = |limit: &Limit| limit.window.used >= NEARLY_USED;
        limit.with(|limit| limit.as_ref().is_some_and(is))
    };
    let color = move || match nearly() {
        true => tokens::warning(),
        false => theme().muted_foreground,
    };
    opens_in(name, says, color, move || {
        sheet.close();
        over.open(What::Limits);
    })
}
