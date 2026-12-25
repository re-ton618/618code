//! The sidebar on the right: the folder the window's current thread works
//! in, as a tree of its files or as what changed in it, since the last
//! commit or in the thread's last turn. Only to look at; what is pressed opens in a tab.

mod changes;
mod last_turn;
mod tree;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::parts::STRIP_HEIGHT;
use super::{Here, here};
use crate::git::What;
use crate::model::folders::{self, Message as FolderMessage, Place, View as FileView};
use crate::model::tabs::Kind;
use crate::model::windows::{Message as WindowMessage, Page};
use crate::model::{Message, ProjectId};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{caption, pressable, strip};

const PADDING: f32 = 10.0;
const PAGE_TEXT_SIZE: f32 = 11.0;
/// The line over a page, as a project's in the other sidebar.
const HEAD_HEIGHT: f32 = 29.0;
/// The column of the letters that tell what happened to a file.
const LETTER_WIDTH: f32 = 12.0;
const LETTER_SIZE: f32 = 10.0;
const FIGURE_SIZE: f32 = 10.0;

pub(super) fn folder() -> impl IntoElement {
    let Here { store, window } = here();
    let project = store.select(move |model| folders::project(model, window));
    let page = store.select(move |model| {
        let window = model.windows.get(window);
        window.map(|of| of.page).unwrap_or_default()
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(header(page))
        .child(dynamic(move || {
            let (project, page) = (project.get(), page.get());
            untracked(|| match (project, page) {
                (None, _) => strip("Open a thread to see its folder.").into_element(),
                (Some(project), Page::Files) => tree::tree(project).into_element(),
                (Some(project), Page::Git) => changes::changes(project).into_element(),
            })
        }))
}

/// The two pages, in line with the tabs.
fn header(page: Memo<Page>) -> View {
    let here = here();
    let cell = move |of: Page, says: &'static str| {
        half(
            move || says.into(),
            move || page.get() == of,
            move || WindowMessage::PageChosen(here.window, of),
        )
    };
    halves(
        STRIP_HEIGHT,
        cell(Page::Files, "Files"),
        cell(Page::Git, "Git"),
    )
}

/// A row of two cells, of which one is chosen.
fn halves(height: f32, first: ButtonElement, second: ButtonElement) -> View {
    let border = move || theme().border;
    view()
        .w_full()
        .h(px(height + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(first)
        .child(second.border_l_1().border_color(border))
}

/// One of them, which chooses by `message`.
fn half(
    says: impl Fn() -> SharedString + Copy + 'static,
    chosen: impl Fn() -> bool + Copy + 'static,
    message: impl Fn() -> WindowMessage + 'static,
) -> ButtonElement {
    let here = here();
    let color = move |other: fn() -> AdaptiveColor| {
        move || {
            if chosen() { theme().primary } else { other() }
        }
    };
    let cell = button()
        .group()
        .flex_1()
        .h_full()
        .items_center()
        .justify_center()
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    pressable!(cell, background)
        .accessibility_label(says)
        .selected(chosen)
        .on_press(move || here.dispatch(Message::Windows(message())))
        .child(
            text(says)
                .text_size(px(PAGE_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(color(|| theme().muted_foreground))
                .group_hover(move |s| s.text_color(color(|| theme().foreground))),
        )
}

/// The line over a page.
fn head() -> View {
    view()
        .w_full()
        .h(px(HEAD_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(PADDING))
        .px(px(PADDING))
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
}

/// The letter of what happened to a file, in the color of its lines in a
/// diff; one that has both has neither's.
fn letter(what: impl Fn() -> Option<What> + Copy + 'static) -> Text {
    caption(move || what().map_or("", What::letter), LETTER_SIZE)
        .w(px(LETTER_WIDTH))
        .flex_shrink_0()
        .text_right()
        .text_color(move || match what() {
            Some(What::Added) => tokens::success(),
            Some(What::Deleted) => theme().destructive,
            _ => theme().muted_foreground,
        })
}

/// Shows the file, or its changes, in a tab.
fn open(here: Here, project: ProjectId, path: SharedString, view: FileView) {
    here.dispatch(Message::Folders(FolderMessage::Opened {
        window: here.window,
        project,
        path,
        view,
    }));
}

/// `rows`, each `height` high, where they were when this page last showed
/// the folder.
fn kept(here: Here, project: ProjectId, page: Place, height: f32, rows: List) -> List {
    let store = here.store;
    let first = store.peek(|model| folders::first_row(model, project, page));
    rows.estimated_item_size(px(height))
        .initial_scroll_index(first)
        .on_scroll(move |event: &ScrollEvent| {
            let first = (event.offset.y.0 / height).max(0.0) as usize;
            let scrolled = FolderMessage::PageScrolled(project, page, first);
            store.dispatch(Message::Folders(scrolled));
        })
        .flex_1()
        .min_h(px(0.0))
}

/// The path of the file in front in this window, if it is one of the
/// project's and shows `view`.
fn in_front(here: Here, project: ProjectId, view: FileView) -> Memo<Option<SharedString>> {
    let focused = here.focused();
    here.store.select(move |model| {
        let Some(Kind::File(id)) = focused.get() else {
            return None;
        };
        let file = folders::open(model, id)?;
        (file.project == project && file.view == view).then(|| file.path.clone())
    })
}
