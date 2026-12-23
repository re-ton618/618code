//! Appearance: the theme the app is drawn in.

use nsh_core::prelude::*;

use super::picker::picker;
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

    let all = tokens::Id::ALL.map(|id| (id.slug().into(), id.label().into()));
    let list = picker(
        "Theme",
        all.into(),
        move || chosen.get().slug().into(),
        move |slug| {
            if let Some(id) = tokens::Id::from_slug(&slug) {
                choose(id);
            }
        },
    )
    .w(px(PICKER_WIDTH))
    .flex_shrink_0();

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
