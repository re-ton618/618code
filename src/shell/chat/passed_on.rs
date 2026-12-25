//! A message that Capri passed on: the mark it has in its thread, and how
//! her own tab tells of it.
//!
//! ```text
//! │ ↑ │ Told     Fix login · harbor                        Sent │  28
//! │   Run the tests again.                                      │
//! ```

use nsh_base::theme;
use nsh_core::prelude::*;

use super::prose;
use super::row::{
    self, Line, Loudness, Mark, Outcome, columns, end_padding, mark_column, still_height,
};
use crate::model::capri::talk::Went;
use crate::theme as tokens;
use crate::ui::Icon;

const PADDING_BOTTOM: f32 = 10.0;
const MARK_GAP: f32 = 6.0;
const MARK_ICON_SIZE: f32 = 10.0;

/// The mark, under what the message says.
pub(super) fn mark() -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(MARK_GAP))
        .pt(px(MARK_GAP))
        .child(
            Icon::Speaker
                .view(MARK_ICON_SIZE)
                .text_color(tokens::text_faint),
        )
        .child(
            text("Through Capri")
                .text_size(px(row::text_size()))
                .number_of_lines(1)
                .text_color(tokens::text_faint),
        )
}

/// The message as her tab has it.
pub(in crate::shell) fn passed_on(to: SharedString, words: SharedString, went: Went) -> View {
    let says = |of: &'static str| Outcome::Said(of.into(), Loudness::Faint);
    let (mark, verb, outcome, why) = match went {
        Went::Soon => (Mark::Live, "Telling", says("Alt+` stops it"), None),
        Went::Waits => (
            Mark::Of(Icon::Send, Loudness::Quiet),
            "Told",
            says("Waits"),
            None,
        ),
        Went::Yes => {
            let mark = Mark::Of(Icon::Send, Loudness::Quiet);
            (mark, "Told", says("Sent"), None)
        }
        Went::No(why) => {
            let mark = Mark::Of(Icon::Close, Loudness::Bad);
            (mark, "Not told", Outcome::None, Some(why))
        }
    };
    let line = Line {
        mark,
        verb: verb.into(),
        target: to,
        outcome,
        ..Line::default()
    };
    let says = |words: SharedString| text(words).select_text();
    view()
        .w_full()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(columns(computed(move || line.clone()), still_height()))
        .child(
            view()
                .w_full()
                .pl(px(mark_column()))
                .pr(px(end_padding()))
                .pb(px(PADDING_BOTTOM))
                .child(
                    says(words)
                        .text_size(px(prose::text_size()))
                        .line_height(px(prose::line_height()))
                        .text_color(move || theme().foreground),
                )
                .children(why.map(|why| {
                    says(why)
                        .pt(px(MARK_GAP))
                        .text_size(px(row::text_size()))
                        .text_color(move || theme().muted_foreground)
                })),
        )
}
