//! Appearance: the theme the app is drawn in.

use nsh_base::{SelectEntry, SelectItem, select, theme};
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::model::Message;
use crate::model::settings::Message as SettingsMessage;
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{self, choice, edged, label_column_row, section_title};

/// A ‹ or › cell: square to its row.
const STEPPER_WIDTH: f32 = ui::ROW_HEIGHT + CHROME_BORDER_WIDTH;
/// The list's trigger between them: fixed, wide enough for the longest
/// name, so the steps stay put as the themes change.
const PICKER_WIDTH: f32 = 180.0;
/// The list of themes: its rows, its inset above and below them, and the
/// most of it shown before it scrolls.
const LIST_ROW_HEIGHT: f32 = 30.0;
const LIST_PADDING: f32 = 4.0;
const LIST_MAX_HEIGHT: f32 = 360.0;
/// Clears the row's line under the trigger.
const LIST_OFFSET: f32 = 1.0;

pub(super) fn page() -> View {
    view()
        .w_full()
        .child(section_title("Theme"))
        .child(theme_row())
        .child(kind_row())
}

/// "Theme", then at the right end, fixed in size: the previous theme, the
/// list of every theme showing the chosen one's name, and the next theme.
/// The steps go round at either end of the list.
fn theme_row() -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let chosen = store.select(|model| model.settings.theme);
    let choose = move |id| store.dispatch(Message::Settings(SettingsMessage::ThemeChosen(id)));
    let step = move |glyph: &'static str, label: &'static str, by: isize| {
        edged(ui::button(glyph, move || {
            let at = tokens::Id::ALL
                .iter()
                .position(|id| *id == chosen.get_untracked())
                .unwrap_or(0);
            choose(tokens::Id::ALL[stepped(at, by, tokens::Id::ALL.len())]);
        }))
        .accessibility_label(label)
        .w(px(STEPPER_WIDTH))
        .justify_center()
    };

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
            text(move || SharedString::from(chosen.get().label()))
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground),
        );
    let items: Vec<SelectItem> = tokens::Id::ALL
        .into_iter()
        .map(|id| SelectItem::new(id.slug(), id.label()))
        .collect();
    let list = select()
        .items(items)
        .value(move || SharedString::from(chosen.get().slug()))
        .on_change(move |slug: &Option<SharedString>| {
            if let Some(id) = slug.as_deref().and_then(tokens::Id::from_slug) {
                choose(id);
            }
        })
        .accessibility_label("Theme")
        .trigger(trigger)
        .offset(px(LIST_OFFSET))
        .popup_style(|s| {
            s.py(px(LIST_PADDING))
                .max_h(px(LIST_MAX_HEIGHT))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
        })
        .item_style(|s| s.h(px(LIST_ROW_HEIGHT)).flex_row().items_center())
        .item_class("focus:bg-card")
        .render_item(move |entry: &SelectEntry| {
            let id = tokens::Id::ALL[entry.index as usize];
            list_row(id, move || chosen.get() == id)
        })
        .w(px(PICKER_WIDTH))
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(border);

    label_column_row("Theme")
        .child(view().flex_1().min_w(px(0.0)))
        .child(step("\u{2039}", "Previous theme", -1))
        .child(list)
        .child(step("\u{203a}", "Next theme", 1))
}

/// Dark or light: the theme of 618's own look, or its light counterpart.
fn kind_row() -> View {
    let Here { store, .. } = here();
    let chosen = store.select(|model| model.settings.theme);
    let kind = move |label, id: tokens::Id| {
        choice(
            label,
            move || chosen.get().is_light() == id.is_light(),
            move || {
                if chosen.get_untracked().is_light() != id.is_light() {
                    store.dispatch(Message::Settings(SettingsMessage::ThemeChosen(id)));
                }
            },
        )
    };
    label_column_row("Kind")
        .child(kind("Dark", tokens::Id::DarkModern))
        .child(kind("Light", tokens::Id::LightModern))
}

/// `at` moved `by` along a list of `count`, going round at its ends.
fn stepped(at: usize, by: isize, count: usize) -> usize {
    (at as isize + by).rem_euclid(count as isize) as usize
}

/// A theme in the list: its name; the `chosen` one's in the accent on a
/// tint of it.
fn list_row(id: tokens::Id, chosen: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .size_full()
        .flex_row()
        .items_center()
        .px(px(CELL_PADDING))
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        .child(
            text(id.label())
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen() {
                        theme().primary
                    } else {
                        theme().popover_foreground
                    }
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn the_steps_go_round_at_either_end() {
        assert_eq!(stepped(0, -1, 5), 4);
        assert_eq!(stepped(4, 1, 5), 0);
        assert_eq!(stepped(2, 1, 5), 3);
        assert_eq!(stepped(2, -1, 5), 1);
    }
}
