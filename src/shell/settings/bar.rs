//! The items of the bar under the workspace, as a section of a page: the ones
//! it shows first, in their order, each with the cells that move it and the
//! one that hides it, then the hidden ones.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::model::Message;
use crate::model::bar::{Change, Item};
use crate::model::keybinds::Action;
use crate::model::settings::Message as SettingsMessage;
use crate::shell::parts::keys;
use crate::shell::{Here, here};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{
    Icon, Tone, chrome_button, chrome_text_button, edged, hint, pressable, section_title, strip,
    tag,
};

/// An item's line; the cells that move it are square to it.
const ROW_HEIGHT: f32 = 28.0 + CHROME_BORDER_WIDTH;
const MOVE_ICON_SIZE: f32 = 10.0;
/// The cell that shows or hides an item: room for "HIDDEN".
const SHOWN_WIDTH: f32 = 72.0;
const NOT_HIDDEN: &str = "It cannot be hidden: nothing listens unseen";

pub(super) fn section() -> View {
    let Here { store, .. } = here();
    let items = store.select(|model| model.settings.bar.listed());
    let key = store.select(|model| keys(model, Action::ToggleTerminal));
    let send = move |change| {
        store.dispatch(Message::Settings(SettingsMessage::BarChanged(change)));
    };
    let reset = edged(chrome_text_button("Reset", move || send(Change::Reset)))
        .accessibility_label("Reset the bottom bar");
    view()
        .w_full()
        .child(section_title("Bottom bar").child(reset))
        .child(each(
            items,
            |item| item.label(),
            move |item, _| row(item.get_untracked(), send),
        ))
        .child(strip(move || {
            let key = key.get();
            SharedString::from(format!(
                "First is leftmost. In a narrow window the changed lines and some words give way \
                 first, then whole cells, but never the microphone's. {key} opens the terminals while their cell is hidden too; \
                 it comes back to say why one could not start. Usage limits are only asked for \
                 while they are shown."
            ))
        }).border_b_1().border_color(move || theme().border))
}

/// What is to be known of an item beside its name.
fn about(item: Item, shown: bool) -> &'static str {
    match item {
        Item::Microphone => "Only while in use, and then always in sight",
        Item::AtWork if shown => "Take the room between left and right",
        Item::AtWork => "Their room between left and right stays",
        _ => "",
    }
}

/// A line, which `send`s what is to change.
fn row(item: Item, send: impl Fn(Change) + Copy + 'static) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let shown = store.select(move |model| model.settings.bar.shows(item));
    let placed = store.select(move |model| model.settings.bar.placed().any(|of| of == item));
    let name = item.label();
    let said = |says: Text| says.text_size(px(TEXT_SIZE)).number_of_lines(1);
    let shift = move |icon, earlier: bool| {
        let label = if earlier {
            "Move earlier"
        } else {
            "Move later"
        };
        let change = Change::Moved { item, earlier };
        edged(chrome_button(
            icon,
            MOVE_ICON_SIZE,
            label,
            Tone::Quiet,
            move || send(change),
        ))
        .accessibility_label(format!("{label}: {name}"))
        .w(px(ROW_HEIGHT))
    };
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(border)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex_row()
                .items_center()
                .gap(px(CELL_PADDING))
                .px(px(CELL_PADDING))
                .child(said(text(name)).flex_shrink_0().text_color(move || {
                    if shown.get() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }))
                .child(
                    said(text(move || about(item, shown.get())))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(placed, move || {
            view()
                .h_full()
                .flex_shrink_0()
                .flex_row()
                .child(shift(Icon::ChevronUp, true))
                .child(shift(Icon::ChevronDown, false))
        }))
        .child(if item.can_hide() {
            toggle(item, shown, send).into_element()
        } else {
            view()
                .w(px(SHOWN_WIDTH))
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_color(border)
                .role(AccessibilityRole::Text)
                .label(NOT_HIDDEN)
                .tooltip(hint(NOT_HIDDEN))
                .child(tag("ALWAYS"))
                .into_element()
        })
}

/// The cell that hides an item, or shows it again.
fn toggle(item: Item, shown: Memo<bool>, send: impl Fn(Change) + 'static) -> impl IntoElement {
    let cell = edged(nsh_base::button())
        .group()
        .w(px(SHOWN_WIDTH))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center();
    pressable!(cell, card)
        .selected(shown)
        .accessibility_label(move || {
            let does = if shown.get() { "Hide" } else { "Show" };
            SharedString::from(format!("{does}: {}", item.label()))
        })
        .on_press(move || send(Change::Toggled(item)))
        .child(
            tag(move || SharedString::from(if shown.get() { "SHOWN" } else { "HIDDEN" }))
                .text_color(move || {
                    if shown.get() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}
