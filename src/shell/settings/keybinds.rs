//! Keybinds: the preset, what is held for its keys and how far a resizing
//! one goes; then every action with its keystroke.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::model::Message;
use crate::model::keybinds::{APPLE, Action, Base, Change, Keybinds, OS, Preset, STEPS, Section};
use crate::model::settings::Message as SettingsMessage;
use crate::shell::{Here, here};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{choice, label_column_row, section_title};

const ROW_HEIGHT: f32 = 28.0 + CHROME_BORDER_WIDTH;
const KEYS_WIDTH: f32 = 180.0;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let keybinds = store.select(|model| model.settings.keybinds);
    let send = move |change| store.dispatch(Message::Settings(SettingsMessage::Keybinds(change)));
    let steps = STEPS.map(|step| {
        choice(
            format!("{step}%"),
            move || keybinds.get().step == step,
            move || send(Change::Step(step)),
        )
    });
    let page = view()
        .w_full()
        .child(section_title("Keys"))
        .child(label_column_row("Preset").children(Preset::ALL.map(|of| {
            choice(
                of.label(),
                move || keybinds.get().preset == of,
                move || send(Change::Preset(of)),
            )
        })))
        .child(label_column_row("Modifier").children(Base::ALL.map(|of| {
            choice(
                of.label(),
                move || keybinds.get().base == of,
                move || send(Change::Base(of)),
            )
        })))
        .child(label_column_row("Resize by").children(steps));
    Section::ALL.into_iter().fold(page, |page, section| {
        page.child(section_title(section.label()))
            .children(Action::of(section).map(move |action| action_row(keybinds, action)))
    })
}

/// An action and its keystroke.
fn action_row(keybinds: Memo<Keybinds>, action: Action) -> View {
    let border = move || theme().border;
    let line = |says: Text| says.text_size(px(TEXT_SIZE)).number_of_lines(1);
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
                .px(px(CELL_PADDING))
                .justify_center()
                .child(line(text(action.label())).text_color(move || theme().foreground)),
        )
        .child(
            view()
                .w(px(KEYS_WIDTH))
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_color(border)
                .child(
                    line(text(move || {
                        keybinds
                            .get()
                            .keystroke(action)
                            .map_or(SharedString::from("None"), |keys| {
                                keys.label(OS, APPLE).into()
                            })
                    }))
                    .text_color(move || theme().muted_foreground),
                ),
        )
}
