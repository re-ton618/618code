//! The page of a thread nothing was said in yet: where it is to work and with
//! what, over the message box, which has the keyboard at once. It begins from
//! the default profile, and with its first message.

use nsh_core::prelude::*;

use super::bar::{back_cell, bar, title};
use super::menu::{self, choice_with};
use super::rows::{opens, pick, section};
use super::{composer, setup};
use crate::format;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ProjectId, ThreadId, select};
use crate::shell::{Here, here};

/// So many folders have a row each; more are in a list.
const ROWS: usize = 3;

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
                .child(section("Folder"))
                .child(folder(thread))
                .child(section("With"))
                .child(setup::rows(thread)),
        )
        .child(composer::composer(thread))
}

/// The folders it can work in.
fn folder(thread: ThreadId) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let sheet = menu::sheet();
    let projects = store.select(select::projects);
    let project = store.select(move |model| Some(model.desk(thread)?.project));
    let choose = move |id: ProjectId| {
        here.dispatch(Message::Threads(ThreadMessage::ProjectChosen(thread, id)));
    };
    let list = move || {
        let (chosen, folders) = store.peek(|model| {
            let folders = model.projects.iter();
            let folders = folders.map(|of| (of.id, of.name.clone(), format::path(&of.folder)));
            let chosen = model.desk(thread).map(|desk| desk.project);
            (chosen, folders.collect::<Vec<_>>())
        });
        view().children(folders.into_iter().map(|(id, name, path)| {
            choice_with(name, path, chosen == Some(id), move || choose(id))
        }))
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
                .children(projects.into_iter().map(|(id, name)| {
                    pick(name, move || project.get() == Some(id), move || choose(id))
                }))
                .into_element()
        }))
    })
}
