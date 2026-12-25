//! The rows of a form and the cells in them: a name in a fixed column,
//! then cells that fill the rest, each with its left edge.

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use super::{hint, pressable, tag};
use crate::shell::phone;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};

/// A form row, and a single-line field in one.
pub(crate) const ROW_HEIGHT: f32 = 36.0;
/// The name column of a [`label_column_row`].
const LABEL_COLUMN_WIDTH: f32 = 78.0;
/// A cell's inset, and its text.
const CELL_PADDING: f32 = 10.0;

fn cell_text_size() -> f32 {
    phone::size(11.0, 14.0)
}

/// A section title: 28 and its bottom line, as column titles are.
pub(crate) const SECTION_TITLE_HEIGHT: f32 = 29.0;

/// A flat, borderless text cell of a row, in the text color.
pub(crate) fn button(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let label: SharedString = label.into();
    let says = said(label.clone()).text_color(move || theme().foreground);
    cell(label, says, on_press)
}

/// A [`button`] in the accent, semibold: the action a row is for.
pub(crate) fn accent_button(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let label: SharedString = label.into();
    let says = said(label.clone())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().primary);
    cell(label, says, on_press)
}

/// One of a row of equal cells that choose one of a few, with its left
/// edge: the chosen one in the accent on a tint of it, the rest muted. A
/// name that is longer than its cell is cut, and the cell tells the whole of
/// it on hover.
pub(crate) fn choice(
    label: impl Into<SharedString>,
    chosen: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let label: SharedString = label.into();
    let color = move |other: fn() -> AdaptiveColor| {
        move || {
            if chosen() { theme().primary } else { other() }
        }
    };
    let says = said(label.clone())
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .text_color(color(|| theme().muted_foreground))
        .group_hover(move |s| s.text_color(color(|| theme().foreground)));
    edged(cell(label.clone(), says, on_press))
        .flex_1()
        .min_w(px(0.0))
        .justify_center()
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        .selected(chosen)
        .tooltip(hint(label))
}

/// A cell of a row on `background`: as tall as its row, `card` on hover.
/// The caller sets its width and its edge.
fn cell(label: SharedString, says: Text, on_press: impl Fn() + 'static) -> ButtonElement {
    let cell = nsh_base::button()
        .group()
        .h_full()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .px(px(CELL_PADDING));
    pressable!(cell, card)
        .accessibility_label(label)
        .on_press(on_press)
        .child(says)
}

fn said(says: impl Into<SharedString>) -> Text {
    let says: SharedString = says.into();
    text(says)
        .text_size(px(cell_text_size()))
        .number_of_lines(1)
}

/// `cell` with the left edge a cell of a [`label_column_row`] owns.
pub(crate) fn edged(cell: ButtonElement) -> ButtonElement {
    cell.border_l_1().border_color(move || theme().border)
}

/// The cells of a row where which there are changes, as one element.
pub(crate) fn cells(cells: impl Iterator<Item = ButtonElement>) -> AnyElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .children(cells.collect::<Vec<_>>())
        .into_element()
}

/// A form row, 36 and its bottom line: its name in a column at least
/// [`LABEL_COLUMN_WIDTH`] wide, wider when the name needs it, muted; then
/// the cells the caller adds, each with its left edge, filling the rest.
/// Rows of a scrolling page each own the line under them.
pub(crate) fn label_column_row(name: &'static str) -> View {
    label_column_row_of(name, LABEL_COLUMN_WIDTH)
}

/// The same with a column at least `column` wide, for a page with longer
/// names: all of its rows have it, and their cells begin in line.
pub(crate) fn label_column_row_of(name: &'static str, column: f32) -> View {
    view()
        .w_full()
        .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .min_w(px(column))
                .h_full()
                .flex_shrink_0()
                .px(px(CELL_PADDING))
                .justify_center()
                .child(
                    text(name)
                        .text_size(px(cell_text_size()))
                        .number_of_lines(1)
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

/// The title of a section of a page: 28 and its bottom line on `card`, a
/// 10pt uppercase tag, then room for the section's actions, which the
/// caller adds as trailing cells with their left edges.
pub(crate) fn section_title(label: impl Into<SharedString>) -> View {
    let label: SharedString = label.into();
    view()
        .w_full()
        .h(px(SECTION_TITLE_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::Header)
        .label(label.clone())
        .child(
            view()
                .h_full()
                // A name of the user's own gives way to the cells after it.
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .px(px(phone::size(CELL_PADDING, phone::PADDING)))
                .justify_center()
                .child(tag(label.to_uppercase())),
        )
        .child(view().flex_1())
}
