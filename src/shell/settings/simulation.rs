//! Simulation: how fast the simulated agents work, whether all of them
//! stream at once, and the way back to the demo data.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::model::Message;
use crate::model::settings::{Message as SettingsMessage, Speed};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{accent_button, choice, edged, label_column_row, section_title, strip};

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let speed = store.select(|model| model.settings.speed);
    let stress = store.select(|model| model.settings.stress);
    let send = move |message| store.dispatch(Message::Settings(message));
    view()
        .w_full()
        .child(section_title("Agents"))
        .child(label_column_row("Speed").children(Speed::ALL.map(|of| {
            choice(
                of.label(),
                move || speed.get() == of,
                move || send(SettingsMessage::SpeedChosen(of)),
            )
        })))
        .child(label_column_row("Stream in every thread").children(
            [("Off", false), ("On", true)].map(|(label, on)| {
                choice(
                    label,
                    move || stress.get() == on,
                    move || send(SettingsMessage::StressChosen(on)),
                )
            }),
        ))
        .child(
            strip("Keeps every thread writing, to see how the app holds up under load.")
                .border_b_1()
                .border_color(move || theme().border),
        )
        .child(section_title("Demo data"))
        .child(
            label_column_row("Threads")
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .px(px(CELL_PADDING))
                        .justify_center()
                        .child(
                            text("Go back to the original threads.")
                                .text_size(px(TEXT_SIZE))
                                .number_of_lines(1)
                                .text_color(tokens::text_faint),
                        ),
                )
                .child(edged(accent_button("Reset", move || {
                    send(SettingsMessage::DemoReset);
                }))),
        )
}
