//! Layout: which sidebars this window has, how a composer is while its
//! thread works and which way what it sends goes then, and how tool calls
//! show.

use nsh_core::prelude::*;

use crate::model::keybinds::Action;
use crate::model::settings::{Message as SettingsMessage, Sending, ToolDensity, WhileWorking};
use crate::model::windows::Region;
use crate::model::{Message, select};
use crate::shell::parts::keys;
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title, strip};

pub(super) fn page() -> View {
    let Here { store, window } = here();
    let composer = store.select(|model| model.settings.composer);
    let tools = store.select(|model| model.settings.tools);
    let sending = store.select(|model| model.settings.sending);
    let other = store.select(|model| keys(model, Action::SendOther));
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
        .child(
            label_column_row("While it works").children(Sending::ALL.map(|of| {
                choice(
                    of.label(),
                    move || sending.get() == of,
                    move || send(SettingsMessage::SendingChosen(of)),
                )
            })),
        )
        .child(strip(move || {
            let other = other.get();
            SharedString::from(format!(
                "A message to a thread that works goes into the turn that runs (steer), or waits \
                 for the end of it (queue). {other} sends one the other way. Commands, and \
                 messages after you changed the model, effort or permission, always wait."
            ))
        }))
}
