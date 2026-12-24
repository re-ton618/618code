//! Capri: whether she is there, the model she thinks with, her key, and
//! the talk with her, which can be had from here too.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::TITLE;
use crate::app::APP_ID;
use crate::model::capri::{self, Exchange, KEY, Message as CapriMessage, Phase};
use crate::model::settings::Message as SettingsMessage;
use crate::model::{Message, catalog};
use crate::shell::model_list::model_list;
use crate::shell::{Here, here};
use crate::ui::{
    accent_button, choice, chrome_text_button, edged, label_column_row, percent_slider,
    section_title, strip, warning_strip,
};

/// Between a question and its answer.
const EXCHANGE_GAP: f32 = 2.0;
const EXCHANGE_PADDING: f32 = 8.0;
/// "100%" stands still as it changes.
const PERCENT_WIDTH: f32 = 32.0;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.capri.on);
    view()
        .w_full()
        .child(section_title("Capri"))
        .child(on_row())
        .child(model_rows())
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
                .child(talk())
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
        let own = &model.settings.capri.model;
        if own.is_empty() {
            let of = &model.settings.default_profile().model;
            format!("{}, as in the default profile", catalog::name(model, of)).into()
        } else {
            catalog::name(model, own)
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
            move || model_list(move || chosen.get(), pick),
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
                 hl.bind(\"ALT + grave\", hl.dsp.global(\"{APP_ID}:{KEY}\"))"
            )))
        }))
}

/// Whether the compositor is one that leaves an app's keys to its settings.
fn on_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

fn talk() -> View {
    let Here { store, .. } = here();
    let phase = store.select(capri::phase);
    let trouble = store.select(|model| model.capri.trouble.clone());
    let exchanges = store.select(|model| model.capri.talk.clone());
    let some = computed(move || exchanges.with(|all| !all.is_empty()));
    let tell = move |message| store.dispatch(Message::Capri(message));
    view()
        .w_full()
        .child(section_title("Talk").child(when(some, move || {
            chrome_text_button("Start over", move || tell(CapriMessage::Forgotten))
                .border_l_1()
                .border_color(move || theme().border)
        })))
        .child(label_column_row("Now").child(dynamic(move || {
            let phase = phase.get();
            let (label, message) = match phase {
                None => ("Talk to her", CapriMessage::Pressed),
                Some(Phase::Opening) => ("Opening the microphone\u{2026}", CapriMessage::Hushed),
                Some(Phase::Listening) => ("Listening. Press to send", CapriMessage::Pressed),
                Some(Phase::Thinking) => ("Thinking. Press to stop", CapriMessage::Hushed),
                Some(Phase::Speaking) => ("Talking. Press to stop", CapriMessage::Hushed),
            };
            let press = accent_button(label, move || tell(message.clone()));
            edged(press).flex_1().min_w(px(0.0)).justify_center()
        })))
        .child(dynamic(move || {
            let why = trouble.get()?;
            Some(lined(warning_strip(why)).into_element())
        }))
        .child(when(
            move || !some.get(),
            || strip("Nothing was said yet. What you two say stays here until the app closes."),
        ))
        .child(dynamic(move || {
            // The last one first: that is the one looked for.
            let all = exchanges.get();
            untracked(|| all.iter().rev().map(exchange).collect::<Vec<_>>())
        }))
}

/// What was asked, and what she said to it.
fn exchange(of: &Exchange) -> View {
    let says = |says: &SharedString| {
        text(says.clone())
            .selectable(true)
            .text_size(px(TEXT_SIZE))
            .line_height(nsh_core::LineHeight::Multiple(1.5))
    };
    lined(
        view()
            .w_full()
            .px(px(CELL_PADDING))
            .py(px(EXCHANGE_PADDING))
            .gap(px(EXCHANGE_GAP))
            .child(says(&of.asked).text_color(move || theme().muted_foreground))
            .child(says(&of.said).text_color(move || theme().foreground)),
    )
}
