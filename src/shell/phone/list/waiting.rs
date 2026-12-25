//! What waits for the user, before all folders: what each thread asks, and the
//! cells that answer it. A press on what it asks opens the thread, where there
//! is more to see.

use nsh_base::theme;
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::row::{LINE_HEIGHT, first_line, frame, opens};
use crate::model::chrome::{self, Asks};
use crate::model::tabs::Kind;
use crate::model::{ThreadId, select};
use crate::shell::chat::MONO;
use crate::shell::phone::SMALL_SIZE;
use crate::shell::phone::rows::{note, section};
use crate::shell::{Here, agents, here};
use crate::theme as tokens;

/// What is to be allowed is shown to its last letter, or is not allowed from
/// here: this is the most the list has room for.
const MOST_LETTERS: usize = 400;
const MOST_ROWS: usize = 10;
/// The most lines of what is cut, and of why it is asked.
const MOST_LINES: u32 = 4;
const WHY_LINES: u32 = 2;
/// Between what it wants, why, and what exactly that is.
const GAP: f32 = 3.0;

pub(super) fn waiting(threads: Memo<Vec<ThreadId>>) -> View {
    let some = computed(move || threads.with(|threads| !threads.is_empty()));
    view()
        .w_full()
        .child(when(some, || section("Needs you")))
        .child(each(
            threads,
            |thread| *thread,
            |thread, _| item(thread.get_untracked()),
        ))
}

/// Whether all of what it asks can be seen here.
fn is_seen_whole(asks: &Asks) -> bool {
    match asks {
        Asks::Approval { what, .. } => {
            what.chars().count() <= MOST_LETTERS && what.lines().count() <= MOST_ROWS
        }
        Asks::Question { .. } => true,
    }
}

fn item(id: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let title = move || line.with(|line| line.title.clone());
    let status = computed(move || line.with(|line| line.status));
    let asks = store.select(move |model| chrome::asks(model, id));
    let here_too = computed(move || asks.with(|asks| asks.as_ref().is_none_or(is_seen_whole)));
    let small = |says: SharedString| {
        text(says)
            .text_size(px(SMALL_SIZE))
            .line_height(LineHeight::Multiple(LINE_HEIGHT))
    };
    let about = dynamic(move || {
        let asks = asks.get()?;
        let whole = is_seen_whole(&asks);
        Some(match asks {
            Asks::Approval {
                wants,
                what,
                reason,
                ..
            } => {
                let what = small(what)
                    .font_family(MONO)
                    .text_color(move || theme().foreground);
                view()
                    .w_full()
                    .gap(px(GAP))
                    .child(small(wants.into()).text_color(tokens::warning))
                    .when(!reason.is_empty(), |about| {
                        about.child(small(reason).number_of_lines(WHY_LINES))
                    })
                    .child(match whole {
                        true => what,
                        false => what.number_of_lines(MOST_LINES),
                    })
                    .into_element()
            }
            Asks::Question { text, .. } => small(text).number_of_lines(MOST_LINES).into_element(),
        })
    });
    let named = text(title).font_weight(FontWeight::SEMIBOLD);
    let open = opens(
        here,
        id,
        view()
            .child(first_line(id, named, status, Some(store.time_of(id))))
            .child(about),
    )
    .accessibility_label(move || SharedString::from(format!("Open {}", title())))
    .on_press(move || here.show(Kind::Thread(id)));
    view()
        .w_full()
        .child(frame().bg(tokens::warning_tint).child(open))
        .child(when(here_too, move || agents::answers(id)).otherwise(|| {
            note("This is too long to show here. Open the thread to see all of it and answer.")
        }))
}
