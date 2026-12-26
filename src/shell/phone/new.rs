//! The page of a thread nothing was said in yet: where it is to work and with
//! what, over the message box, which has the keyboard at once. It begins from
//! the default profile, and with its first message.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::bar::{back_cell, bar, title};
use super::menu::{self, choice_with, row};
use super::over::{What, over};
use super::rows::{does, opens, pick, section};
use super::{composer, setup};
use crate::format;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ProjectId, ThreadId, select};
use crate::shell::{Here, here};

/// So many folders have a row each; more are in a list.
const ROWS: usize = 3;
const ANOTHER: &str = "Another folder\u{2026}";

pub(super) fn page(thread: ThreadId) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar().child(back_cell()).child(title("New thread")))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .keyboard_taps(KeyboardTaps::Handled)
                .child(folder(thread))
                .child(setup::profile(thread))
                .child(setup::rows(thread)),
        )
        .child(composer::composer(thread))
}

/// The folders it can work in.
fn folder(thread: ThreadId) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let sheet = menu::sheet();
    let over = over();
    // At the desk the system has a dialog for it.
    let on_phone = store.peek(|model| model.computer.is_some());
    let another = move || over.open(What::Folder(thread));
    let projects = store.select(select::projects);
    let project = store.select(move |model| Some(model.desk(thread)?.project));
    let choose = move |id: ProjectId| {
        here.dispatch(Message::Threads(ThreadMessage::ProjectChosen(thread, id)));
    };
    let list = move || {
        let chosen = project.get_untracked();
        let folders: Vec<_> = store.peek(|model| {
            let folders = model.projects.iter();
            let folders = folders.map(|of| (of.id, of.name.clone(), format::path(&of.folder)));
            folders.collect()
        });
        view()
            .children(folders.into_iter().map(|(id, name, path)| {
                choice_with(name, path, chosen == Some(id), move || choose(id))
            }))
            .when(on_phone, |list| list.child(row(ANOTHER, another)))
    };
    let named = store.select(move |model| select::works_in(model, thread).0);
    dynamic(move || {
        let projects = projects.get();
        Some(untracked(|| {
            if projects.len() > ROWS {
                return opens("Folder", named, move || sheet.open("Folder", list)).into_element();
            }
            view()
                .w_full()
                .child(section("Folder"))
                .children(projects.into_iter().map(|(id, name)| {
                    pick(name, move || project.get() == Some(id), move || choose(id))
                }))
                .when(on_phone, |list| {
                    list.child(does(|| ANOTHER.into(), || theme().foreground, another))
                })
                .child(section("With"))
                .into_element()
        }))
    })
}
