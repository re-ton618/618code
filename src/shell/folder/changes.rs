//! What changed in a folder: since its last commit, with the branch and the
//! lines in all, or in the last turn ([`super::last_turn`]). A row for each
//! file, which opens its changes.

use std::rc::Rc;

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::{FIGURE_SIZE, HEAD_HEIGHT, PADDING, half, halves, head, in_front, last_turn};
use super::{letter, open};
use crate::git::{Changed, Status};
use crate::model::folders::{self, View as FileView, parted};
use crate::model::windows::{Message as WindowMessage, Page, Since};
use crate::model::{self, ProjectId, select};
use crate::shell::parts::changed_lines;
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{hint, pressable, strip};

/// A row, its line included.
const ROW_HEIGHT: f32 = 25.0;
/// As high as the line under it.
const SWITCH_HEIGHT: f32 = HEAD_HEIGHT - CHROME_BORDER_WIDTH;
const TEXT_SIZE: f32 = 11.0;
const FOLDER_SIZE: f32 = 10.0;
const GAP: f32 = 6.0;

pub(super) fn changes(project: ProjectId) -> View {
    let Here { store, window } = here();
    let since = store.select(move |model| {
        let window = model.windows.get(window);
        window.map(|of| of.since).unwrap_or_default()
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(switch(since))
        .child(dynamic(move || {
            let since = since.get();
            untracked(|| match since {
                Since::Commit => since_commit(project).into_element(),
                Since::Turn => last_turn::last_turn(project).into_element(),
            })
        }))
}

/// Which changes are shown. The last turn is this one while it goes on.
fn switch(since: Memo<Since>) -> View {
    let here = here();
    let goes_on = here.store.select(move |model| {
        let thread = select::current(model, here.window);
        thread.is_some_and(|thread| model::last_turn::goes_on(model, thread))
    });
    let turn = move || {
        if goes_on.get() {
            "This turn"
        } else {
            "Last turn"
        }
        .into()
    };
    let choose = move |of| move || WindowMessage::SinceChosen(here.window, of);
    halves(
        SWITCH_HEIGHT,
        half(
            || "All changes".into(),
            move || since.get() == Since::Commit,
            choose(Since::Commit),
        ),
        half(
            turn,
            move || since.get() == Since::Turn,
            choose(Since::Turn),
        ),
    )
}

fn since_commit(project: ProjectId) -> View {
    let Here { store, .. } = here();
    let status = store.select(move |model| folders::status(model, project));
    // Which of the three there is to show: it is not made anew as it
    // changes.
    let shape = computed(move || {
        status.with(|status| match status {
            None => None,
            Some(Ok(_)) => Some(Ok(())),
            Some(Err(why)) => Some(Err(why.clone())),
        })
    });
    view().flex_1().min_h(px(0.0)).child(dynamic(move || {
        Some(match shape.get()? {
            Err(why) => strip(why).into_element(),
            Ok(()) => untracked(|| {
                let status = computed(move || status.get()?.ok());
                known(project, status).into_element()
            }),
        })
    }))
}

fn known(project: ProjectId, status: Memo<Option<Rc<Status>>>) -> View {
    let branch =
        move || status.with(|of| of.as_ref().map(|of| of.branch.clone()).unwrap_or_default());
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(sum("Branch", branch, hint(branch), status))
        .child(when(
            move || status.with(|of| of.as_ref().is_some_and(|of| of.files.is_empty())),
            || strip("Nothing changed since the last commit."),
        ))
        .child(files(project, status, FileView::Changes, Since::Commit))
}

/// The line over the files: what they are the changes of, and their lines in
/// all.
pub(super) fn sum(
    label: &'static str,
    of: impl Fn() -> SharedString + 'static,
    hint: AnyElement,
    status: Memo<Option<Rc<Status>>>,
) -> View {
    let lines = move || status.with(|of| of.as_ref().map(|of| of.lines()));
    head()
        .role(AccessibilityRole::Text)
        .label(label)
        .child(
            text(of)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground)
                .tooltip(hint),
        )
        .child(changed_lines(lines, FIGURE_SIZE))
}

/// The files that changed, each of which opens in `view`.
pub(super) fn files(
    project: ProjectId,
    status: Memo<Option<Rc<Status>>>,
    view: FileView,
    since: Since,
) -> List {
    let here = here();
    let front = in_front(here, project, view);
    let count = computed(move || status.with(|of| of.as_ref().map_or(0, |of| of.files.len())));
    let rows = list(count, move |at| {
        let file = computed(move || status.with(|of| of.as_ref()?.files.get(at.index()).cloned()));
        line(here, project, file, view, front)
    });
    super::kept(here, project, (Page::Git, since), ROW_HEIGHT, rows)
}

/// A file: its name, the folder it is in where there is room, its lines and
/// what happened to it.
fn line(
    here: Here,
    project: ProjectId,
    file: Memo<Option<Changed>>,
    view: FileView,
    front: Memo<Option<SharedString>>,
) -> impl IntoElement {
    let path = move || file.with(|file| file.as_ref().map(|file| file.path.clone()));
    let part = move |of: fn((&str, &str)) -> String| {
        move || SharedString::from(path().map(|path| of(parted(&path))).unwrap_or_default())
    };
    let what = move || file.with(|file| file.as_ref().map(|file| file.what));
    let chosen = computed(move || path().is_some() && path() == front.get());
    let cell = button()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    pressable!(cell, card)
        .selected(chosen)
        .accessibility_label(move || {
            let word = what().map_or("", |what| what.word());
            SharedString::from(format!("{}, {word}", path().unwrap_or_default()))
        })
        .tooltip(hint(move || {
            file.with(|file| match file {
                Some(Changed {
                    path,
                    was: Some(was),
                    ..
                }) => format!("{path}\nwas {was}").into(),
                Some(file) => file.path.clone(),
                None => SharedString::default(),
            })
        }))
        .on_press(move || {
            if let Some(file) = file.get_untracked() {
                open(here, project, file.path, view);
            }
        })
        .child(
            text(part(|(_, name)| name.to_owned()))
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen.get() {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                }),
        )
        .child(
            text(part(|(within, _)| within.to_owned()))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(FOLDER_SIZE))
                .number_of_lines(1)
                .text_color(tokens::text_faint),
        )
        .child(changed_lines(
            move || file.with(|file| file.as_ref()?.lines),
            FIGURE_SIZE,
        ))
        .child(letter(what))
}
