//! Notifications: which news of the threads the system shows and which make
//! a sound ([`crate::model::news`]), and how loud the app is.

use nsh_base::theme;
use nsh_core::notifications::NotificationPermission;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE, lined};
use crate::TITLE;
use crate::model::Message;
use crate::model::settings::{Alerts, Message as SettingsMessage};
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, percent_slider, section_title, strip, warning_strip};

/// "100%" stands still as it changes.
const PERCENT_WIDTH: f32 = 32.0;

/// One of the switches.
pub(in crate::shell) type Switch = fn(&mut Alerts) -> &mut bool;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let system = store.select(|model| model.news.system);
    view()
        .w_full()
        .child(section_title("Notifications"))
        .child(dynamic(move || {
            silent(system.get()).map(|why| lined(warning_strip(why)))
        }))
        .child(switch("Needs you", |of| &mut of.needs_you))
        .child(switch("Failed", |of| &mut of.failed))
        .child(switch("Finished", |of| &mut of.finished))
        .child(lined(strip(
            "Your system shows them, with what a thread asks or why it failed. A press opens the \
             thread. Subagents and the threads you mute are never told of.",
        )))
        .child(section_title("Sounds"))
        .child(switch("Needs you", |of| &mut of.needs_you_sound))
        .child(switch("Finished", |of| &mut of.finished_sound))
        .child(lined(strip(
            "Two short knocks as a thread needs you or failed, one long note as one finished. \
             They wait while Capri is busy or a microphone is open. The long one is not made \
             where Capri tells what finished, which is on her page.",
        )))
        .child(section_title(format!("{TITLE}'s volume")))
        .child(volume_row())
        .child(lined(strip(format!(
            "How loud everything {TITLE} plays is: these sounds, Capri and her two tones. Your \
             system's volume and other apps' stay as they are."
        ))))
}

/// Why the system shows none, where that is so.
fn silent(system: Option<NotificationPermission>) -> Option<&'static str> {
    match system? {
        NotificationPermission::Unavailable => Some(
            "Your system shows no notifications: nothing that takes them is running. The sounds \
             still work.",
        ),
        NotificationPermission::Denied => Some(
            "Your system does not let this app show notifications. Its own settings change that. \
             The sounds still work.",
        ),
        NotificationPermission::Granted | NotificationPermission::Default => None,
    }
}

/// Whether that one is on, and what turns it.
pub(in crate::shell) fn alert(of: Switch) -> (Memo<bool>, impl Fn(bool) + Copy) {
    let Here { store, .. } = here();
    let on = store.select(move |model| *of(&mut model.settings.alerts.clone()));
    let turn = move |on| {
        let mut alerts = store.peek(|model| model.settings.alerts);
        *of(&mut alerts) = on;
        store.dispatch(Message::Settings(SettingsMessage::AlertsChosen(alerts)));
    };
    (on, turn)
}

fn switch(name: &'static str, of: Switch) -> View {
    let (on, turn) = alert(of);
    label_column_row(name).children(
        [("On", true), ("Off", false)]
            .map(|(label, there)| choice(label, move || on.get() == there, move || turn(there))),
    )
}

fn volume_row() -> View {
    let Here { store, .. } = here();
    let volume = store.select(|model| model.settings.volume);
    let choose = move |volume| {
        store.dispatch(Message::Settings(SettingsMessage::VolumeChosen(volume)));
    };
    label_column_row("Volume").child(
        view()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex_row()
            .items_center()
            .gap(px(CELL_PADDING))
            .px(px(CELL_PADDING))
            .border_l_1()
            .border_color(move || theme().border)
            .child(percent_slider("Volume", volume, choose))
            .child(
                text(move || SharedString::from(format!("{}%", volume.get())))
                    .w(px(PERCENT_WIDTH))
                    .flex_shrink_0()
                    .text_right()
                    .tabular_nums()
                    .text_size(px(TEXT_SIZE))
                    .text_color(move || theme().foreground),
            ),
    )
}
