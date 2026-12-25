//! What several regions draw the same way.

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use super::beat::beat;
use super::phone;
use crate::model::keybinds::{APPLE, Action, OS};
use crate::model::{Model, Status};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_button, hint};

/// A bar, its line included.
pub(super) const BAR_HEIGHT: f32 = 40.0;
/// An icon cell of a bar, its edge included: square between the lines, as
/// every cell is that has only an icon.
pub(super) const BAR_CELL_WIDTH: f32 = BAR_HEIGHT - CHROME_BORDER_WIDTH;
/// Icons in bars and headers.
pub(super) const BAR_ICON_SIZE: f32 = 12.0;
/// The header of a tab group or of the sidebar: its cells are this tall,
/// with its bottom line under.
pub(super) const STRIP_HEIGHT: f32 = 32.0;

/// The room of a status mark, and the square in it of a thread that works.
pub(super) const MARK_SIZE: f32 = 12.0;
const SQUARE_SIZE: f32 = 6.0;

/// The keys of `action`, as they are written.
pub(super) fn keys(model: &Model, action: Action) -> SharedString {
    let keys = model.settings.keybinds.keystroke(action);
    keys.map_or_else(SharedString::default, |keys| keys.label(OS, APPLE).into())
}

/// The cell that puts a strip away, with its left edge. It is as wide as the
/// strip is tall, which goes by its text.
pub(super) fn dismiss(on_press: impl Fn() + 'static) -> ButtonElement {
    let width = signal(BAR_CELL_WIDTH);
    chrome_button(Icon::Close, BAR_ICON_SIZE, "Dismiss", Tone::Quiet, on_press)
        .on_layout(move |frame: &Bounds<Points>| {
            width.set(frame.size.height.0 + CHROME_BORDER_WIDTH);
        })
        .w(move || px(width.get()))
        .min_h(px(phone::size(0.0, phone::CELL_HEIGHT)))
        // The strip has no height for a cell to be all of: it stretches to it.
        .h(Length::Auto)
        .self_stretch()
        .border_l_1()
        .border_color(move || theme().border)
        .tooltip(hint("Dismiss"))
}

/// The mark of a thread that is at work or needs a look: a live square while
/// it runs, a warning while it waits for the user, a cross where it failed.
/// One at rest has none, and takes no room for it: that it finished is told
/// by colors.
pub(super) fn status_mark(status: impl Fn() -> Status + 'static) -> impl IntoElement {
    let status = computed(status);
    dynamic(move || {
        let status = status.get();
        let mark = match status {
            Status::Running => live_square().into_element(),
            Status::AwaitsApproval | Status::AwaitsAnswer => Icon::Warning
                .view(MARK_SIZE)
                .text_color(tokens::warning)
                .into_element(),
            Status::Failed { .. } => Icon::Close
                .view(MARK_SIZE)
                .text_color(move || theme().destructive)
                .into_element(),
            Status::Idle | Status::Done => return None,
        };
        Some(
            view()
                .w(px(MARK_SIZE))
                .h(px(MARK_SIZE))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .role(AccessibilityRole::Image)
                .label(status.label())
                .child(mark),
        )
    })
}

/// A [`status_mark`] in a column of its own, for rows that line up whether
/// or not they have one.
pub(super) fn mark_column(status: impl Fn() -> Status + 'static) -> View {
    view()
        .w(px(MARK_SIZE))
        .flex_shrink_0()
        .child(status_mark(status))
}

/// The mark of anything that goes on. It fades and comes back, or stands
/// still where the system is asked for less motion.
pub(super) fn live_square() -> impl IntoElement {
    let beat = beat();
    dynamic(move || {
        let mark = square().bg(move || theme().primary);
        if reduce_motion() {
            mark
        } else {
            mark.bind_opacity(&beat.mark())
        }
    })
}

pub(super) fn square() -> View {
    view().w(px(SQUARE_SIZE)).h(px(SQUARE_SIZE)).flex_shrink_0()
}

/// A cell that says two things of a thread, one over the other, its right
/// edge included.
pub(super) const INFO_WIDTH: f32 = 112.0;
const INFO_PADDING: f32 = 10.0;
const OVER_TEXT_SIZE: f32 = 11.0;
const UNDER_TEXT_SIZE: f32 = 10.0;

/// `cell`, a column, with the first thing over the second and quieter one.
pub(super) fn info(cell: View, says: Memo<(SharedString, SharedString)>) -> View {
    cell.px(px(INFO_PADDING))
        .child(
            text(move || says.with(|(over, _)| over.clone()))
                .text_size(px(OVER_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || says.with(|(_, under)| under.clone()))
                .text_size(px(UNDER_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
}

/// Between the lines added and those removed.
const LINES_GAP: f32 = 4.0;

/// How many lines were added and removed, in text of this size: nothing of
/// what is none, nor where it is not known.
pub(super) fn changed_lines(
    lines: impl Fn() -> Option<(u32, u32)> + Copy + 'static,
    text_size: f32,
) -> View {
    let figure = move |sign: char, of: fn((u32, u32)) -> u32, color: fn() -> AdaptiveColor| {
        let count = computed(move || lines().map_or(0, of));
        when(
            move || count.get() > 0,
            move || {
                text(move || SharedString::from(format!("{sign}{}", count.get())))
                    .text_size(px(text_size))
                    .tabular_nums()
                    .number_of_lines(1)
                    .text_color(color)
            },
        )
    };
    view()
        .flex_shrink_0()
        .flex_row()
        .gap(px(LINES_GAP))
        .child(figure('+', |(added, _)| added, tokens::success))
        .child(figure(
            '\u{2212}',
            |(_, removed)| removed,
            || theme().destructive,
        ))
}

/// The color of what a thread does now, by its status.
pub(super) fn doing_color(status: Status) -> AdaptiveColor {
    match status {
        Status::AwaitsApproval | Status::AwaitsAnswer => tokens::warning(),
        Status::Failed { .. } => theme().destructive,
        Status::Running => theme().foreground,
        Status::Idle | Status::Done => theme().muted_foreground,
    }
}

/// The color of a time or a status beside a title: the warning's while the
/// thread waits for the user, else quiet.
pub(super) fn quiet_color(status: Status) -> AdaptiveColor {
    if status.awaits_user() {
        tokens::warning()
    } else {
        theme().muted_foreground
    }
}
