//! The way to the terminals, which run out of sight: pressed, one shows over
//! the window, and pressed again it hides. A square beside the glyph tells
//! that something runs in one, and the color of what failed that something
//! did, until it was looked at.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::Message;
use crate::model::terminals::{Mark, Message as TerminalMessage};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, square};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, hint};

/// The cell, its right edge included.
pub(super) const WIDTH: f32 = BAR_CELL_WIDTH;
const MARK_GAP: f32 = 5.0;

/// The cell, which `overview` tells what to say.
pub(super) fn terminals(overview: Memo<Option<(Mark, SharedString)>>) -> View {
    let Here { store, window } = here();
    let mark = computed(move || overview.with(|of| of.as_ref().map(|of| of.0).unwrap_or_default()));
    let cell = chrome_button(
        Icon::Terminal,
        BAR_ICON_SIZE,
        "Terminals",
        Tone::Quiet,
        move || store.dispatch(Message::Terminals(TerminalMessage::Toggled(window))),
    )
    .w(px(WIDTH))
    .gap(px(MARK_GAP))
    .border_r_1()
    .border_color(move || theme().border)
    .style_when(
        move || mark.get() == Mark::Failed,
        |s| s.bg(tokens::failed_tint),
    )
    .tooltip(hint(move || {
        overview.with(|of| of.as_ref().map(|of| of.1.clone()).unwrap_or_default())
    }))
    .child(when(
        move || mark.get() != Mark::Rest,
        move || {
            square().bg(move || match mark.get() {
                Mark::Failed => theme().destructive,
                Mark::Runs | Mark::Rest => theme().primary,
            })
        },
    ));
    view().h_full().flex_shrink_0().child(cell)
}
