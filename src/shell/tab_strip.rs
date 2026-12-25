//! The header of a tab group: its tabs, each with the mark of its thread
//! while that is at work or needs a look, a menu and a close cell.

use std::cell::Cell;

use nsh_base::theme;
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;
use nsh_core::{RevealOptions, ScrollAlignment};

use super::Here;
use super::parts::{MARK_SIZE, STRIP_HEIGHT, status_mark};
use crate::model::folders::{self, View as FileView};
use crate::model::keybinds::Action;
use crate::model::select;
use crate::model::side_questions;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message, Status, WindowId};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, MenuRows, Tone, chrome_button, hint, menu_divider, menu_row, subject_menu};

/// A tab, its right edge included.
const TAB_WIDTH: f32 = 160.0;
const TAB_PADDING: f32 = 12.0;
const TAB_TEXT_SIZE: f32 = 11.0;
/// Between a thread's mark and its title.
const MARK_GAP: f32 = 7.0;
/// The tab's inline close cell.
const CLOSE_WIDTH: f32 = 24.0;
const CLOSE_ICON_SIZE: f32 = 10.0;
/// How far from the pointer a dragged tab's name follows it.
const PREVIEW_OFFSET: f32 = 14.0;
/// The longest a window's name gets in a menu.
const WINDOW_NAME_LENGTH: usize = 32;

/// A tab group's header: its tabs in their order, then the menu that opens
/// more, on `card` with its bottom line. The dock area makes the tabs of
/// [`tab`]s: a press on one shows it, dragging it moves it to another
/// place in a header, into another group, to a side of one or out of the
/// window. Tabs that do not fit scroll sideways, the menu staying at the
/// end.
pub(super) fn tab_bar(style: StyleRefinement) -> StyleRefinement {
    style
        .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .min_w(px(0.0))
        .overflow_hidden()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
}

/// What a tab shows; it owns its right edge. The one its group shows
/// takes the body's `background` and is in the text color, the rest stay
/// `card` and muted. A thread that finished and was not looked at has its
/// title in the success color. Which pane has the focus is the pane's to show.
pub(super) fn tab(here: Here, kind: Kind, shown: bool) -> impl IntoElement {
    let Here { store, window } = here;
    let tabs = move |message| here.dispatch(Message::Windows(WindowMessage::Tabs(window, message)));
    let title = store.select(move |model| select::tab_title(model, kind));

    let status = store.select(move |model| {
        let thread = kind.thread();
        thread.map_or(Status::Idle, |thread| select::status(model, thread))
    });

    let mark = match kind {
        Kind::Thread(_) => Some(status_mark(move || status.get()).into_element()),
        Kind::File(id) => {
            let view = store.peek(|model| folders::open(model, id).map(|open| open.view));
            let icon = match view {
                Some(FileView::Changes | FileView::Turn(_)) => Icon::Edit,
                _ => Icon::File,
            };
            Some(
                icon.view(MARK_SIZE)
                    .text_color(tokens::text_faint)
                    .into_element(),
            )
        }
        Kind::Settings | Kind::Agents | Kind::Usage | Kind::Capri => None,
    };
    let label = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .pl(px(TAB_PADDING))
        .flex_row()
        .items_center()
        .gap(px(MARK_GAP))
        .overflow_hidden()
        .tooltip(hint(move || title.get()))
        .children(mark)
        .child(
            text(move || title.get())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TAB_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if status.get() == Status::Done {
                        tokens::success()
                    } else if shown {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        );

    // NSH brings a tab that is shown into view, but one that is new before it
    // is there: where the strip is full it would stay out of sight.
    let me = element_ref();
    let is_new = Cell::new(shown);
    let tab = view()
        .element_ref(&me)
        .on_layout(move |_: &Bounds<Points>| {
            if is_new.replace(false) {
                let least = RevealOptions::default().vertical(ScrollAlignment::Nearest);
                me.reveal(least.animated(false));
            }
        })
        .w(px(TAB_WIDTH))
        .h(px(STRIP_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || {
            if shown {
                theme().background
            } else {
                theme().card
            }
        })
        .border_r_1()
        .border_color(move || theme().border)
        .on_mouse_up(move |_: &MouseEvent| tabs(TabMessage::Focus(kind)))
        .child(label)
        .child(
            chrome_button(
                Icon::Close,
                CLOSE_ICON_SIZE,
                "Close tab",
                Tone::Danger,
                move || tabs(TabMessage::Close(kind)),
            )
            .w(px(CLOSE_WIDTH)),
        );
    subject_menu(tab, move |rows| menu(here, kind, rows))
}

/// What can be done with a tab.
fn menu(here: Here, kind: Kind, rows: MenuRows) -> MenuRows {
    let Here { store, window } = here;
    let windows = move |message| here.dispatch(Message::Windows(message));
    let asks = store.peek(|model| {
        kind.thread()
            .filter(|&of| side_questions::can_ask(model, of))
    });
    let (others, alone, running) = store.peek(|model| {
        let others: Vec<(WindowId, SharedString)> = model
            .windows
            .others(window)
            .map(|other| {
                let front = other.tabs.focus();
                let title = front.map(|kind| select::tab_title(model, kind));
                (other.id, called(other.id, title))
            })
            .collect();
        let alone = model
            .windows
            .get(window)
            .is_some_and(|of| of.tabs.kinds().len() == 1);
        let running = kind.thread().filter(|thread| {
            model
                .threads
                .get(thread)
                .is_some_and(|thread| thread.status.in_turn())
        });
        (others, alone, running)
    });

    rows.when(!alone, |rows| {
        let split = move |side| move || here.open_aside(kind, side);
        rows.child(menu_row("Split right", split(Placement::Right)))
            .child(menu_row("Split down", split(Placement::Bottom)))
            .child(menu_divider())
    })
    // The only tab of an extra window has one to itself already.
    .when(!alone || window.is_main(), |rows| {
        rows.child(menu_row("Move to new window", move || {
            windows(WindowMessage::Moved(kind, None));
        }))
    })
    .map(|rows| {
        others.into_iter().fold(rows, |rows, (other, name)| {
            rows.child(menu_row(format!("Move to {name}"), move || {
                windows(WindowMessage::Moved(kind, Some(other)));
            }))
        })
    })
    .child(menu_divider())
    .when_some(asks, |rows, thread| {
        rows.child(menu_row("Ask on the side", move || {
            here.dispatch(Message::Threads(ThreadMessage::AskOnSide(thread)));
        }))
    })
    .when_some(running, |rows, thread| {
        rows.child(menu_row("Stop", move || {
            here.dispatch(Message::Threads(ThreadMessage::Stopped(thread)));
        }))
    })
    .child(menu_row("Close tab", move || {
        windows(WindowMessage::Tabs(window, TabMessage::Close(kind)));
    }))
}

/// What a window is called in a menu: the main one as that, another by the
/// title of the tab in front.
fn called(id: WindowId, title: Option<SharedString>) -> SharedString {
    match title {
        Some(title) if !id.is_main() => {
            let short: String = title.chars().take(WINDOW_NAME_LENGTH).collect();
            let cut = if short.len() < title.len() {
                "\u{2026}"
            } else {
                ""
            };
            format!("\u{201c}{}{cut}\u{201d}", short.trim_end()).into()
        }
        _ => "the main window".into(),
    }
}

/// The cell of a pane that fills the workspace, which gives the others
/// their room back.
pub(super) fn unzoom(Here { store, window }: Here) -> impl IntoElement {
    chrome_button(
        Icon::Maximize,
        CLOSE_ICON_SIZE,
        "Show all panes",
        Tone::Accent,
        move || store.press(window, Action::Zoom),
    )
    .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
    .border_r_1()
    .border_color(move || theme().border)
}

/// A dragged tab's name, following the pointer.
pub(super) fn drag_preview(here: Here, kind: Kind) -> impl IntoElement {
    let title = here.store.peek(|model| select::tab_title(model, kind));
    view()
        .ml(px(PREVIEW_OFFSET))
        .mt(px(PREVIEW_OFFSET))
        .max_w(px(TAB_WIDTH))
        .h(px(STRIP_HEIGHT))
        .px(px(TAB_PADDING))
        .justify_center()
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().primary)
        .child(
            text(title)
                .text_size(px(TAB_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().popover_foreground),
        )
}
