//! Background: what becomes of the app as its window closes, and of the
//! computer's sleep while an agent works.

use nsh_core::prelude::*;

use crate::TITLE;
use crate::awake;
use crate::model::Message;
use crate::model::settings::{Message as SettingsMessage, WhenClosed};
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title, strip};

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let send = move |message| store.dispatch(Message::Settings(message));
    let when_closed = store.select(|model| model.settings.when_closed);
    let stay_awake = store.select(|model| model.settings.stay_awake);
    let page = view()
        .w_full()
        .child(section_title("When the window closes"))
        .child(label_column_row(TITLE).children(WhenClosed::ALL.map(|of| {
            choice(
                of.label(),
                move || when_closed.get() == of,
                move || send(SettingsMessage::WhenClosedChosen(of)),
            )
        })))
        .child(
            strip(format!(
                "Without a window, agents and terminals go on. The tray icon opens it again, and \
                 so does starting {TITLE}. Quit in the File menu ends it all."
            ))
            .border_b_1()
            .border_color(move || nsh_base::theme().border),
        );
    // Not where nothing does it.
    if !awake::CAN {
        return page;
    }
    page.child(section_title("While an agent works"))
        .child(label_column_row("Computer").children(
            [("Stays awake", true), ("May sleep", false)].map(|(label, on)| {
                choice(
                    label,
                    move || stay_awake.get() == on,
                    move || send(SettingsMessage::StayAwakeChosen(on)),
                )
            }),
        ))
        .child(strip(
            "The screen still turns off, and closing the lid still works. A thread that only \
             waits for you keeps nothing awake.",
        ))
}
