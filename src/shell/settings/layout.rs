//! Layout: which sidebars this window has, how a composer is while its
//! thread works, and how tool calls show.

use nsh_core::prelude::*;

use crate::model::keybinds::Action;
use crate::model::settings::{Message as SettingsMessage, ToolDensity, WhileWorking};
use crate::model::windows::Region;
use crate::model::{Message, select};
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title};

pub(super) fn page() -> View {
    let Here { store, window } = here();
    let composer = store.select(|model| model.settings.composer);
    let tools = store.select(|model| model.settings.tools);
    let shown = move |name, region, action| {
        let shows = store.select(move |model| select::shows_sidebar(model, window, region));
        label_column_row(name).children([("Shown", true), ("Hidden", false)].map(
            |(label, shown)| {
                choice(
                    label,
                    move || shows.get() == shown,
                    move || {
                        if shows.get_untracked() != shown {
                            store.press(window, action);
                        }
                    },
                )
            },
        ))
    };
    let send = move |message| store.dispatch(Message::Settings(message));
    view()
        .w_full()
        .child(section_title("Window"))
        .child(shown("Threads", Region::Threads, Action::ToggleSidebar))
        .child(shown("Files", Region::Folder, Action::ToggleFolder))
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
