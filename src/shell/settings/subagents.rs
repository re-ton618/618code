//! Subagents: what becomes of those at work as their thread's permission
//! or limit changes.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::Message;
use crate::model::settings::{Message as SettingsMessage, RunningSubagents};
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title, strip};

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let running = store.select(|model| model.settings.subagents);
    let choose = move |of| store.dispatch(Message::Settings(SettingsMessage::SubagentsChosen(of)));
    view()
        .w_full()
        .child(section_title("When a thread's permission or limit changes"))
        .child(
            label_column_row("Subagents").children(
                RunningSubagents::ALL
                    .map(|of| choice(of.label(), move || running.get() == of, move || choose(of))),
            ),
        )
        .child(
            strip(
                "Your next message starts the agent again with the new permission or limit, which \
                 ends its subagents. It can wait until they are done.",
            )
            .border_b_1()
            .border_color(move || theme().border),
        )
}
