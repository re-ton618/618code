//! The choice of a folder of the computer's, for a thread that is about to begin:
//! its path, typed or gone through folder by folder. One that is not in the list
//! is added there.

use std::time::Duration;

use nsh_base::{input, theme};
use nsh_core::AutoCapitalize;
use nsh_core::prelude::*;

use super::over::Over;
use super::rows::{note, opens, warning, wide};
use super::{CELL_HEIGHT, PADDING, TEXT_SIZE};
use crate::format;
use crate::model::computer::{self, Message as ComputerMessage};
use crate::model::projects::{Message as ProjectMessage, Purpose};
use crate::model::{Message, Model, ThreadId};
use crate::remote::wire::{Folder, Folders};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::selection;

/// How long nothing more is to be typed before the computer is asked.
const TYPED: Duration = Duration::from_millis(150);
/// The user's own folder.
const HOME: &str = "~/";

/// Where the last folder was added, or the user's own.
fn begins_at(model: &Model) -> String {
    let last = model.projects.iter().max_by_key(|project| project.id);
    let within = last.and_then(|project| {
        let end = project.folder.trim_end_matches(['/', '\\']);
        let name = end.rfind(['/', '\\'])?;
        Some(end[..=name].to_owned())
    });
    within.unwrap_or_else(|| HOME.to_owned())
}

pub(super) fn page(over: Over, thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let typed = signal(store.peek(begins_at));
    // What the computer has, and for which path it was asked.
    let told = signal(None::<(String, Result<Folders, String>)>);
    let is_there = store.select(computer::is_there);
    let last = stored(0_u32);
    effect(move || {
        let path = typed.get();
        if !is_there.get() {
            return;
        }
        let mine = last.get() + 1;
        last.replace(mine);
        spawn(async move {
            if mine > 1 {
                timer(TYPED).await;
            }
            if last.get() != mine {
                return;
            }
            let folders = store.folders_there(path.clone()).await;
            if last.get() == mine {
                told.set(Some((path, folders)));
            }
        });
    });
    // Of another path it is no answer to what is typed.
    let whole = computed(move || {
        let typed = typed.get();
        told.with(|told| match told {
            Some((path, Ok(folders))) if *path == typed => folders.folder.clone(),
            _ => None,
        })
    });

    let adds = store.select(move |model| computer::adds_folder(model, thread));
    let refused = store.select(move |model| computer::refused(model, thread));
    let read = move || {
        if refused.get_untracked().is_some() {
            store.dispatch(Message::Computer(ComputerMessage::RefusalRead(thread)));
        }
    };
    // One of an earlier try, or of the thread itself, is not this page's.
    read();
    let was_adding = stored(false);
    effect(move || {
        let adds = adds.get();
        let is_done = was_adding.replace(adds) && !adds;
        if is_done && untracked(|| refused.get()).is_none() {
            over.close();
        }
    });
    let add = move |path: String| {
        let chosen = ProjectMessage::Chosen(path, Purpose::Thread(thread));
        store.dispatch(Message::Projects(chosen));
        // It was in the list.
        if !adds.get_untracked() {
            over.close();
        }
    };
    let types = move |path: String| {
        read();
        typed.set(path);
    };

    view()
        .flex_1()
        .min_h(px(0.0))
        .child(field(typed, types))
        .child(dynamic(move || {
            let why = refused.get()?;
            Some(untracked(|| warning(why).into_element()))
        }))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .keyboard_taps(KeyboardTaps::Handled)
                .child(dynamic(move || {
                    let (is_there, told) = (is_there.get(), told.get());
                    Some(untracked(|| match told {
                        _ if !is_there => {
                            note("The computer is not there. Its folders show once it is.")
                        }
                        None => note("Looking\u{2026}"),
                        Some((_, Err(why))) => warning(why),
                        Some((path, Ok(folders))) => list(&path, folders, types),
                    }))
                })),
        )
        .child(dynamic(move || {
            if adds.get() {
                return Some(untracked(|| note("Adding it\u{2026}").into_element()));
            }
            let path = whole.get().filter(|_| is_there.get())?;
            Some(untracked(|| {
                let label = format!("Add {}", format::file_name(&path));
                wide(None, label, move || add(path.clone())).into_element()
            }))
        }))
}

/// The path, as it is typed and as presses go on with it. The keyboard comes only
/// as it is pressed: it would hide most of the folders.
fn field(typed: Signal<String>, types: impl Fn(String) + 'static) -> View {
    view()
        .w_full()
        .min_h(px(CELL_HEIGHT))
        .flex_shrink_0()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            input()
                .label("Path of the folder")
                .value(typed)
                .auto_correct(false)
                .auto_capitalize(AutoCapitalize::None)
                .on_change(move |text: &str| types(text.to_owned()))
                .on_submit(move |_: &str| dismiss_keyboard())
                .placeholder(HOME)
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().popover))
                .w_full()
                .min_h(px(CELL_HEIGHT))
                .px(px(PADDING))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
}

/// The folders there are for the `path`; a press goes into one.
fn list(path: &str, folders: Folders, types: impl Fn(String) + Copy + 'static) -> View {
    let Folders {
        found, more, why, ..
    } = folders;
    let within = path.rfind(['/', '\\']).map_or(HOME, |at| &path[..=at]);
    let none = found.is_empty() && why.is_none();
    let is_whole = path.len() == within.len();
    let rows = found.into_iter().map(|Folder { name, branch }| {
        let into = format!("{within}{name}/");
        let branch: SharedString = branch.unwrap_or_default().into();
        let branch = computed(move || branch.clone());
        opens(name, branch, move || types(into.clone()))
    });
    view()
        .w_full()
        .children(why.map(warning))
        .children(rows.collect::<Vec<_>>())
        .when(none, |list| {
            list.child(note(match is_whole {
                true => "There is no folder in this one.",
                false => "No folder there is called so.",
            }))
        })
        .when(more > 0, |list| {
            list.child(note(format!("{more} more. Typing finds them.")))
        })
}
