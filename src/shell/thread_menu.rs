//! The menu of a thread in the sidebar: where it is to open, and how it is
//! put out of the way and brought back ([`crate::model::aside`]).

use nsh_core::prelude::*;

use super::Here;
use crate::model::aside::{self, Message as AsideMessage, Seen, Shelf, times};
use crate::model::news;
use crate::model::side_questions;
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message, ThreadId, select};
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{MenuRows, menu_divider, menu_more, menu_note, menu_row};

/// What is said as a thread asks something, or fails, while it is being put
/// away: it is not.
pub(super) const STAYS: &str = "It needs you now, so it stays.";

/// The rows for the thread as it is when the menu opens.
pub(super) fn thread_menu(here: Here, id: ThreadId) -> impl Fn(MenuRows) -> MenuRows + 'static {
    let kind = Kind::Thread(id);
    let threads = move |message| here.dispatch(Message::Threads(message));
    let put = move |message| here.dispatch(Message::Aside(message));
    let show = move || here.show(kind);
    move |rows| {
        let (shelf, runs, seen) = here.store.peek(|model| {
            let runs = select::status(model, id).in_turn();
            (aside::shelf_of(model, id), runs, aside::seen(model, id))
        });
        let muted = here.store.peek(|model| news::is_muted(model, id));
        let asks = here.store.peek(|model| side_questions::can_ask(model, id));
        let stays = here
            .store
            .select(move |model| aside::stays(model, id, seen));
        let back = move || put(AsideMessage::BroughtBack(id));
        if shelf == Some(Shelf::Archived) {
            let rows = rows.child(menu_row("Restore", back));
            return rows.child(menu_row("Restore and open", move || {
                back();
                show();
            }));
        }
        let rows = rows
            .child(menu_row("Open", show))
            .child(menu_row("Open beside", move || {
                here.open_aside(kind, Placement::Right);
            }))
            .child(menu_row("Move to new window", move || {
                // It is open somewhere first: only a tab moves.
                show();
                here.dispatch(Message::Windows(WindowMessage::Moved(kind, None)));
            }))
            .child(menu_divider())
            .when(asks, |rows| {
                rows.child(menu_row("Ask on the side", move || {
                    threads(ThreadMessage::AskOnSide(id));
                }))
            })
            .when(runs, |rows| {
                rows.child(menu_row("Stop", move || {
                    threads(ThreadMessage::Stopped(id));
                }))
            })
            .when(shelf.is_some(), |rows| {
                rows.child(menu_row("Bring back", back))
            })
            .when(shelf != Some(Shelf::Settled), |rows| {
                rows.child(menu_row("Settle", move || {
                    put(AsideMessage::Settled(id, seen))
                }))
            });
        rows.child(menu_more("Snooze", move |rows| {
            snooze(here, id, seen, rows)
        }))
        .child(menu_row(if muted { "Unmute" } else { "Mute" }, move || {
            threads(ThreadMessage::Muted(id, !muted))
        }))
        .child(menu_row("Archive", move || {
            threads(ThreadMessage::Archived(id));
        }))
        // Last: a row that moves under the pointer is not the one meant.
        .child(when(stays, || menu_note(STAYS, tokens::warning)))
    }
}

/// The times that are offered, and the way to one of the user's own.
fn snooze(here: Here, id: ThreadId, seen: Seen, rows: MenuRows) -> MenuRows {
    let put = move |message| here.dispatch(Message::Aside(message));
    let rows = times::ready(Store::epoch())
        .into_iter()
        .fold(rows, |rows, (name, until)| {
            rows.child(menu_row(name, move || {
                put(AsideMessage::Snoozed(id, until, seen))
            }))
        });
    rows.child(menu_divider())
        .child(menu_row("Pick a time\u{2026}", move || {
            put(AsideMessage::Picking(here.window, id, seen));
        }))
}
