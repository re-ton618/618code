//! A cell that shows what is chosen and opens a list of all there is, for
//! more than a row has cells for.

use nsh_base::{SelectEntry, SelectItem, select, theme};
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::theme as tokens;

/// The list: its rows, its inset above and below them, and the most of it
/// shown before it scrolls.
const LIST_ROW_HEIGHT: f32 = 30.0;
const LIST_PADDING: f32 = 4.0;
const LIST_MAX_HEIGHT: f32 = 360.0;
/// Clears the row's line under the trigger.
const LIST_OFFSET: f32 = 1.0;

/// The cell, with its left edge. Of each of the `items` there is its value
/// and its name; `choose` is given the value of the one taken. The caller
/// sets its width.
pub(super) fn picker(
    label: &'static str,
    items: Vec<(SharedString, SharedString)>,
    chosen: impl Fn() -> SharedString + Copy + 'static,
    choose: impl Fn(SharedString) + 'static,
) -> View {
    let names = items.clone();
    let shown = computed(move || {
        let chosen = chosen();
        let mut names = names.iter();
        let name = names.find(|(value, _)| *value == chosen);
        name.map_or(chosen, |(_, name)| name.clone())
    });
    let trigger = view()
        .size_full()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(CELL_PADDING))
        .transition_colors()
        .hover(|s| s.bg(move || theme().card))
        .active(|s| s.bg(move || theme().border))
        .child(
            text(move || shown.get())
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground),
        );
    let items: Vec<SelectItem> = items
        .into_iter()
        .map(|(value, name)| SelectItem::new(value, name))
        .collect();
    let list = select()
        .items(items)
        .value(chosen)
        .on_change(move |value: &Option<SharedString>| {
            if let Some(value) = value {
                choose(value.clone());
            }
        })
        .accessibility_label(label)
        .trigger(trigger)
        .offset(px(LIST_OFFSET))
        .popup_style(|s| {
            s.py(px(LIST_PADDING))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
        })
        .list_style(|s| s.max_h(px(LIST_MAX_HEIGHT)))
        .item_style(|s| s.h(px(LIST_ROW_HEIGHT)).flex_row().items_center())
        .item_class("focus:bg-card")
        .render_item(move |entry: &SelectEntry| {
            let value = entry.value.clone();
            row(entry.title.clone(), computed(move || chosen() == value))
        })
        .size_full();
    view()
        .h_full()
        .min_w(px(0.0))
        .border_l_1()
        .border_color(move || theme().border)
        .child(list)
}

/// One in the list: its name; the `chosen` one's in the accent on a tint of
/// it.
fn row(name: SharedString, chosen: Memo<bool>) -> View {
    view()
        .w_full()
        .h(px(LIST_ROW_HEIGHT))
        .flex_row()
        .items_center()
        .px(px(CELL_PADDING))
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        .child(
            text(name)
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen.get() {
                        theme().primary
                    } else {
                        theme().popover_foreground
                    }
                }),
        )
}
