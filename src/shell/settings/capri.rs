//! Capri: whether she is there, the model she thinks with, her key, and the
//! app's volume. What she and the user say is in a tab of its own
//! ([`crate::shell::capri`]).

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::TITLE;
use crate::agent::Agent;
use crate::app::APP_ID;
use crate::model::capri::{self, KEY};
use crate::model::settings::Message as SettingsMessage;
use crate::model::tabs::Kind;
use crate::model::{Message, catalog};
use crate::shell::model_list::model_list;
use crate::shell::{Here, here};
use crate::ui::{
    button, choice, edged, label_column_row, percent_slider, section_title, strip, warning_strip,
};

/// "100%" stands still as it changes.
const PERCENT_WIDTH: f32 = 32.0;

pub(super) fn page() -> View {
    let here = here();
    let on = here.store.select(|model| model.settings.capri.on);
    let talk = button("Open her tab", move || here.show(Kind::Capri));
    view()
        .w_full()
        .child(section_title("Capri"))
        .child(on_row())
        .child(model_rows())
        .child(label_column_row("Talk").child(edged(talk).flex_1().justify_center()))
        .child(lined(strip(
            "Ask her what your threads are up to, from any app, and she tells you in a sentence \
             or two. She only reads and talks. The last turns of your threads go to this model \
             with each question; her voice is made on this computer, and its 68 MB are \
             downloaded as she first speaks.",
        )))
        .child(section_title(format!("{TITLE}'s volume")))
        .child(volume_row())
        .child(lined(strip(format!(
            "How loud everything {TITLE} plays is: Capri and her two tones. Your system's volume \
             and other apps' stay as they are. A change is heard from her next words on."
        ))))
        .child(when(on, || {
            view()
                .w_full()
                .child(section_title("Key"))
                .child(key())
                .into_element()
        }))
}

/// The app's volume. It is here as nobody else makes a sound.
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

/// A strip with the line under it that a block of a page owns.
fn lined(strip: View) -> View {
    strip.border_b_1().border_color(move || theme().border)
}

fn on_row() -> View {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.capri.on);
    let turn = move |on| store.dispatch(Message::Settings(SettingsMessage::CapriTurned(on)));
    let of = move |label, there| choice(label, move || on.get() == there, move || turn(there));
    label_column_row("Capri")
        .child(of("On", true))
        .child(of("Off", false))
}

/// The model she thinks with, over the list of them while one is chosen.
fn model_rows() -> View {
    let Here { store, .. } = here();
    let called = store.select(|model| -> SharedString {
        let settings = &model.settings;
        let name = catalog::name(model, Agent::OF_THE_APP, &capri::model_of(settings));
        if !settings.capri.model.is_empty() {
            return name;
        }
        match capri::lends(settings) {
            Some(of) if of.id == settings.default_profile => {
                format!("{name}, as in the default profile").into()
            }
            Some(of) => format!("{name}, as in the profile {}", of.name).into(),
            None => name,
        }
    });
    let chosen = store.select(|model| model.settings.capri.model.clone());
    let choosing = signal(false);
    let pick = move |selector| {
        choosing.set(false);
        store.dispatch(Message::Settings(SettingsMessage::CapriModelChosen(
            selector,
        )));
    };
    view()
        .w_full()
        .child(label_column_row("Model").child(dynamic(move || {
            let called = called.get();
            untracked(|| {
                choice(
                    called,
                    move || choosing.get(),
                    move || choosing.update(|choosing| *choosing = !*choosing),
                )
            })
        })))
        .child(when(
            move || choosing.get(),
            move || model_list(|| Agent::OF_THE_APP, move || chosen.get(), pick),
        ))
}

/// Her key, and what it takes for the system to hear it.
fn key() -> View {
    let Here { store, .. } = here();
    let given = store.select(|model| model.capri.key);
    view()
        .w_full()
        .child(
            label_column_row("Key").child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .px(px(CELL_PADDING))
                    .justify_center()
                    .border_l_1()
                    .border_color(move || theme().border)
                    .child(
                        text("Alt+`   once to talk, again to send")
                            .text_size(px(TEXT_SIZE))
                            .number_of_lines(1)
                            .text_color(move || theme().foreground),
                    ),
            ),
        )
        .child(when(
            move || given.get() == Some(false),
            || {
                lined(warning_strip(
                    "The system did not give the app this key. Something else may have it.",
                ))
            },
        ))
        .children(on_hyprland().then(|| {
            lined(strip(format!(
                "Hyprland gives a key to an app only in its own settings. Add this to yours: \
                 hl.bind(\"ALT + code:49\", hl.dsp.global(\"{APP_ID}:{KEY}\"))"
            )))
        }))
}

/// Whether the compositor is one that leaves an app's keys to its settings.
fn on_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}
