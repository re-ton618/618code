//! The rows of the pages that are no lists of threads, and the wide cell at the
//! bottom of a page. A row is as tall as a finger needs and grows with the
//! system's text; each has the line under it.

use nsh_base::{ButtonElement, Input, button, input, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::{PADDING, SMALL_SIZE, TEXT_SIZE};
use crate::theme as tokens;
use crate::ui::{Icon, pressable, selection, tag};

/// A row of a form, its line included.
const HEIGHT: f32 = 52.0;
const TITLE_HEIGHT: f32 = 36.0;
const PADDING_Y: f32 = 8.0;
const GAP: f32 = 12.0;
pub(super) const ICON_SIZE: f32 = 14.0;
/// The wide cell at the bottom, its line included.
const WIDE_HEIGHT: f32 = 56.0;
const WIDE_ICON_SIZE: f32 = 16.0;
/// What a row's name has of it at the most beside a value.
const NAME_SHARE: f32 = 0.6;
const VALUE_LINE_HEIGHT: f32 = 1.3;
const NOTE_LINE_HEIGHT: f32 = 1.45;

/// The name of what the rows after it are of.
pub(super) fn section(name: &'static str) -> View {
    view()
        .w_full()
        .min_h(px(TITLE_HEIGHT))
        .flex_shrink_0()
        .justify_center()
        .px(px(PADDING))
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::Header)
        .label(name)
        .child(tag(name.to_uppercase()))
}

/// `of` in the look of a row.
pub(super) fn as_row<T: Styled>(of: T) -> T {
    of.w_full()
        .min_h(px(HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .py(px(PADDING_Y))
        .border_b_1()
        .border_color(move || theme().border)
}

fn name_of(name: impl IntoReactive<SharedString>) -> Text {
    text(name)
        .flex_1()
        .min_w(px(0.0))
        .text_size(px(TEXT_SIZE))
        .number_of_lines(2)
}

/// The same beside a value, which has the rest of the row.
fn name_beside(name: impl IntoReactive<SharedString>) -> Text {
    name_of(name)
        .flex_grow(0.0)
        .flex_shrink(0.0)
        .basis(auto())
        .max_w(relative(NAME_SHARE))
}

fn value_of(value: Memo<SharedString>) -> Text {
    text(move || value.get())
        .flex_1()
        .min_w(px(0.0))
        .text_size(px(SMALL_SIZE))
        .line_height(LineHeight::Multiple(VALUE_LINE_HEIGHT))
        .number_of_lines(2)
        .text_right()
        .tabular_nums()
        .text_color(move || theme().muted_foreground)
}

/// A row that only tells.
pub(super) fn tells(name: &'static str, value: Memo<SharedString>) -> View {
    as_row(view())
        .child(name_beside(name))
        .child(value_of(value))
}

/// A row that opens what its value is chosen from.
pub(super) fn opens(
    name: impl Into<SharedString>,
    value: Memo<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    opens_in(name, value, || theme().muted_foreground, on_press)
}

/// The same with its value in this color.
pub(super) fn opens_in(
    name: impl Into<SharedString>,
    value: Memo<SharedString>,
    color: impl Fn() -> AdaptiveColor + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let name: SharedString = name.into();
    let called = name.clone();
    pressable!(as_row(button()), card)
        .accessibility_label(move || match value.get() {
            value if value.is_empty() => called.clone(),
            value => format!("{called}: {value}").into(),
        })
        .on_press(on_press)
        .child(name_beside(name))
        .child(value_of(value).text_color(color))
        .child(
            Icon::ChevronRight
                .view(ICON_SIZE)
                .text_color(tokens::text_faint),
        )
}

/// A row that does something.
pub(super) fn does(
    name: impl Fn() -> SharedString + Copy + 'static,
    color: fn() -> AdaptiveColor,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    pressable!(as_row(button()), card)
        .accessibility_label(name)
        .on_press(on_press)
        .child(name_of(name).text_color(color))
}

/// A row that is one of a few, of which one is chosen, or that is turned on and
/// off by itself.
pub(super) fn pick(
    name: impl Into<SharedString>,
    chosen: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let name: SharedString = name.into();
    pressable!(as_row(button()), card)
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        .selected(chosen)
        .accessibility_label(name.clone())
        .on_press(on_press)
        .child(name_of(name).text_color(move || {
            if chosen() {
                theme().primary
            } else {
                theme().foreground
            }
        }))
        .child(when(chosen, move || {
            Icon::Check
                .view(ICON_SIZE)
                .text_color(move || theme().primary)
        }))
}

/// What is said about the rows before it.
pub(super) fn note(says: impl IntoReactive<SharedString>) -> View {
    said(says, || theme().muted_foreground)
}

/// The same of what needs a look.
pub(super) fn warning(says: impl IntoReactive<SharedString>) -> View {
    said(says, tokens::warning).bg(tokens::warning_tint)
}

fn said(says: impl IntoReactive<SharedString>, color: fn() -> AdaptiveColor) -> View {
    view()
        .w_full()
        .flex_shrink_0()
        .px(px(PADDING))
        .py(px(PADDING_Y))
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            text(says)
                .text_size(px(SMALL_SIZE))
                .line_height(LineHeight::Multiple(NOTE_LINE_HEIGHT))
                .text_color(color),
        )
}

/// A field, in the look of all of them: a page's row, or part of one.
pub(super) fn field(label: &'static str) -> Input {
    input()
        .label(label)
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().popover))
        .px(px(PADDING))
        .text_size(px(TEXT_SIZE))
        .text_color(move || theme().foreground)
}

/// What a page is mostly for, across its bottom, where the thumb is.
pub(super) fn wide(
    icon: Option<Icon>,
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let label: SharedString = label.into();
    let cell = button()
        .w_full()
        .min_h(px(WIDE_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(GAP))
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border);
    pressable!(cell, background)
        .accessibility_label(label.clone())
        .on_press(on_press)
        .children(icon.map(|icon| {
            icon.view(WIDE_ICON_SIZE)
                .text_color(move || theme().primary)
        }))
        .child(
            text(label)
                .text_size(px(TEXT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(move || theme().primary),
        )
}
