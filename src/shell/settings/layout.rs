//! Layout: whether this window has its sidebar, how a composer is while its
//! thread works, and how tool calls show.

use nsh_core::prelude::*;

use crate::model::keybinds::Action;
use crate::model::settings::{Message as SettingsMessage, ToolDensity, WhileWorking};
use crate::model::{Message, select};
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title};

pub(super) fn page() -> View {
    let Here { store, window } = here();
    let composer = store.select(|model| model.settings.composer);
    let tools = store.select(|model| model.settings.tools);
    let sidebar = store.select(move |model| select::shows_sidebar(model, window));
    let send = move |message| store.dispatch(Message::Settings(message));
    view()
        .w_full()
        .child(section_title("Window"))
        .child(
            label_column_row("Sidebar").children([("Shown", true), ("Hidden", false)].map(
                |(label, shown)| {
                    choice(
                        label,
                        move || sidebar.get() == shown,
                        move || {
                            if sidebar.get_untracked() != shown {
                                store.press(window, Action::ToggleSidebar);
                            }
                        },
                    )
                },
            )),
        )
        .child(section_title("Chat"))
        .child(
            label_column_row("Message box").children(WhileWorking::ALL.map(|of| {
                choice(
                    of.label(),
                    move || composer.get() == of,
                    move || send(SettingsMessage::ComposerChosen(of)),
                )
            })),
        )
        .child(
            label_column_row("Tool calls").children(ToolDensity::ALL.map(|of| {
                choice(
                    of.label(),
                    move || tools.get() == of,
                    move || send(SettingsMessage::ToolsChosen(of)),
                )
            })),
        )
}
