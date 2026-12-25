//! What a command the agent carried out itself had to say, as it is and in
//! place; and that the conversation was summed up, which unfolds the summary.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::find;
use super::prose::{self, code_line_height};
use super::row::{self, Line, Loudness, Mark, Outcome};
use super::tools::{self, PADDING_Y, most_height};
use crate::format;
use crate::model::conversation::EntryKind;
use crate::model::find::Part;
use crate::model::{EntryId, ThreadId};
use crate::shell::{Here, here};
use crate::ui::Icon;

/// More lines than show at once have a row over them that folds them.
fn most_lines() -> usize {
    ((most_height() - 2.0 * PADDING_Y) / code_line_height()) as usize
}

pub(super) fn printed(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let says = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Printed(says) => says.clone(),
        _ => SharedString::default(),
    });
    let marks = find::marks(thread, id, Part::Text(0));
    let body = move || tools::command(says, computed(|| false), marks).into_element();
    let count = says.with_untracked(|says| says.lines().count());
    if count <= most_lines() {
        return view().w_full().child(body());
    }
    let line = computed(move || Line {
        mark: Mark::Of(Icon::Terminal, Loudness::Quiet),
        verb: "Printed".into(),
        note: says.with(|says| says.lines().next().unwrap_or_default().to_owned().into()),
        outcome: Outcome::Said(format!("{count} lines").into(), Loudness::Faint),
        ..Line::default()
    });
    row::unfolding(thread, id, line, body)
}

pub(super) fn room(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let line = store.entry(thread, id, |entry| {
        let EntryKind::MadeRoom(room) = &entry.kind else {
            return Line::default();
        };
        let before = format::count(room.before.into());
        let tokens = match room.after {
            Some(after) => format!("{before} \u{2192} {} tokens", format::count(after.into())),
            None => format!("{before} tokens before"),
        };
        Line {
            mark: Mark::Of(Icon::Check, Loudness::Quiet),
            verb: "Summary".into(),
            note: "The agent goes on with this in place of what was said".into(),
            outcome: Outcome::Said(tokens.into(), Loudness::Quiet),
            ..Line::default()
        }
    });
    row::unfolding(thread, id, line, move || {
        view()
            .w_full()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(prose::prose(thread, id))
            .into_element()
    })
}
