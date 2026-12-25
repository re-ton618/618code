//! The files of a folder as a tree, whose folders unfold in place. A file
//! that changed since the last commit has the letter of what happened to
//! it.

use std::rc::Rc;

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::{PADDING, head, in_front, letter, open};
use crate::git::What;
use crate::model::folders::{self, Message as FolderMessage, Of, Row, View as FileView};
use crate::model::windows::{Page, Since};
use crate::model::{Message, ProjectId};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, hint, pressable, strip, tag};

const ROW_HEIGHT: f32 = 22.0;
const TEXT_SIZE: f32 = 11.0;
/// How much farther in what is in a folder is.
const INDENT: f32 = 12.0;
const CHEVRON_SIZE: f32 = 10.0;
const GAP: f32 = 6.0;

pub(super) fn tree(project: ProjectId) -> View {
    let Here { store, .. } = here();
    let rows = store.select(move |model| folders::rows(model, project));
    let trouble = computed(move || rows.with(|rows| rows.clone().err()));
    let name = store.select(move |model| {
        let project = model.project(project);
        project.map(|of| (of.name.to_uppercase(), of.folder.clone()))
    });
    let of = move |read: fn((String, SharedString)) -> SharedString| {
        move || name.get().map(read).unwrap_or_default()
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(
            head()
                .tooltip(hint(of(|(_, folder)| folder)))
                .child(tag(of(|(name, _)| name.into())).flex_1().min_w(px(0.0))),
        )
        .child(dynamic(move || match trouble.get() {
            Some(why) => strip(why).into_element(),
            None => untracked(|| list_of(project, rows)).into_element(),
        }))
}

type Rows = Memo<Result<Rc<[Row]>, SharedString>>;

fn list_of(project: ProjectId, rows: Rows) -> List {
    let here = here();
    let front = in_front(here, project, FileView::Text);
    let count = move || rows.with(|rows| rows.as_ref().map_or(0, |rows| rows.len()));
    super::kept(
        here,
        project,
        (Page::Files, Since::default()),
        ROW_HEIGHT,
        list(count, move |at| {
            let row =
                computed(move || rows.with(|rows| rows.as_ref().ok()?.get(at.index()).cloned()));
            line(here, project, row, front)
        }),
    )
}

/// A line of the list, which goes from one row to another as the list
/// scrolls.
fn line(
    here: Here,
    project: ProjectId,
    row: Memo<Option<Row>>,
    front: Memo<Option<SharedString>>,
) -> impl IntoElement {
    let path = move || row.with(|row| row.as_ref().map(|row| row.path.clone()));
    let name = move || {
        let name = row.with(|row| row.as_ref().map(|row| row.name.clone()));
        name.unwrap_or_default()
    };
    let of = computed(move || row.with(|row| row.as_ref().map(|row| row.of)));
    let what = move || match of.get() {
        Some(Of::File(what)) => what,
        _ => None,
    };
    let trouble = move || of.get() == Some(Of::Trouble);
    let chosen = computed(move || {
        matches!(of.get(), Some(Of::File(_))) && path().is_some() && path() == front.get()
    });
    let press = move || {
        let Some(Row { path, of, .. }) = row.get_untracked() else {
            return;
        };
        match of {
            Of::Folder { .. } => {
                here.dispatch(Message::Folders(FolderMessage::Pressed(project, path)));
            }
            // There is no more to see of it.
            Of::File(Some(What::Deleted)) => open(here, project, path, FileView::Changes),
            Of::File(_) => open(here, project, path, FileView::Text),
            Of::Trouble => {}
        }
    };
    let chevron = move |icon: Icon| {
        icon.view(CHEVRON_SIZE)
            .text_color(tokens::text_faint)
            .group_hover(|s| s.text_color(move || theme().foreground))
    };
    let cell = button()
        .group()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .pr(px(PADDING))
        .pl(move || {
            let depth = row.with(|row| row.as_ref().map_or(0, |row| row.depth));
            px(PADDING + INDENT * f32::from(depth))
        })
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    pressable!(cell, card)
        .selected(chosen)
        .accessibility_label(move || {
            let path = path().unwrap_or_default();
            match of.get() {
                Some(Of::Folder { unfolded: true }) => format!("Collapse {path}").into(),
                Some(Of::Folder { unfolded: false }) => format!("Expand {path}").into(),
                Some(Of::File(Some(what))) => format!("{path}, {}", what.word()).into(),
                Some(Of::Trouble) => name(),
                _ => path,
            }
        })
        // Its name may be cut.
        .tooltip(hint(move || {
            if trouble() {
                name()
            } else {
                path().unwrap_or_default()
            }
        }))
        .disabled(trouble)
        .on_press(press)
        .child(
            view()
                .w(px(CHEVRON_SIZE))
                .flex_shrink_0()
                .child(dynamic(move || {
                    let Some(Of::Folder { unfolded }) = of.get() else {
                        return None;
                    };
                    Some(chevron(if unfolded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    }))
                })),
        )
        .child(
            text(name)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen.get() {
                        theme().primary
                    } else if what() == Some(What::Deleted) || trouble() {
                        tokens::text_faint()
                    } else {
                        theme().foreground
                    }
                }),
        )
        .child(letter(what))
}
