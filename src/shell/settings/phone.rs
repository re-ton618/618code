//! Phone: whether the user's phones may drive the app, which ones do, and the
//! relay between them and this computer. The rows are the ones of the panel in
//! the top bar too ([`crate::shell::top_bar`]), which has the code that pairs
//! one.

use std::time::Duration;

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::voice::field;
use crate::format;
use crate::model::Message;
use crate::model::phones::{self, Message as PhoneMessage};
use crate::model::settings::Message as SettingsMessage;
use crate::remote::pairing::Key;
use crate::shell::parts::{BAR_ICON_SIZE, info};
use crate::shell::{Here, here};
use crate::store::Store;
use crate::ui::{
    Icon, Tone, accent_button, choice, edged, glyph, hint, label_column_row, label_column_row_of,
    pressable, section_title, strip, warning_strip,
};

/// The column of the switches' names, the longest of which it fits.
const SWITCH_COLUMN: f32 = 160.0;
const PHONE_HEIGHT: f32 = 45.0;
const TEXT_SIZE: f32 = 11.0;
/// "Remove?" fits.
const SURE_WIDTH: f32 = 72.0;
/// How long the cell that removes a phone waits for the second press.
const ASKS: Duration = Duration::from_secs(4);

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let none = store.select(|model| model.phones.paired.is_empty());
    view()
        .w_full()
        .child(trouble())
        .child(section_title("Phone"))
        .child(access())
        .child(lined(strip(
            "Your phones can reach the app on this computer. While this is off, or no phone is \
             paired, nothing of it is on the network.",
        )))
        .child(awake())
        .child(lined(strip(
            "While a phone is paired, this computer does not go to sleep by itself, so that the \
             phone can reach it. The screen still turns off.",
        )))
        .child(section_title("Paired phones"))
        .child(phones(true))
        .child(when(none, || {
            lined(strip(
                "None yet. The phone in the top bar shows a code: scan it with 618code on yours.",
            ))
        }))
        .child(lined(strip(
            "A paired phone can do everything your threads may on this computer. Remove one that \
             is lost.",
        )))
        .child(section_title("Relay"))
        .child(relay())
}

/// A strip with the line under it that a block of a page owns.
fn lined(strip: View) -> View {
    strip.border_b_1().border_color(move || theme().border)
}

/// Why no phone can come in, where that is so.
pub(in crate::shell) fn trouble() -> impl IntoElement {
    let trouble = here().store.select(|model| model.phones.trouble.clone());
    dynamic(move || trouble.get().map(|why| lined(warning_strip(why))))
}

/// Whether phones may come in at all.
pub(in crate::shell) fn access() -> View {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.phones.on);
    switch(store, "Phone access", on, SettingsMessage::PhonesTurned)
}

/// Whether the computer stays awake for them.
pub(in crate::shell) fn awake() -> View {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.phones.awake);
    let turned = SettingsMessage::PhonesAwakeChosen;
    switch(store, "Keep this computer awake", on, turned)
}

fn switch(
    store: Store,
    name: &'static str,
    on: Memo<bool>,
    turned: fn(bool) -> SettingsMessage,
) -> View {
    label_column_row_of(name, SWITCH_COLUMN).children([("On", true), ("Off", false)].map(
        |(label, there)| {
            choice(
                label,
                move || on.get() == there,
                move || store.dispatch(Message::Settings(turned(there))),
            )
        },
    ))
}

/// A row for each phone that is paired, which tells since when where it is
/// `dated`.
pub(in crate::shell) fn phones(dated: bool) -> View {
    let Here { store, .. } = here();
    let keys = store.select(|model| {
        let paired = model.phones.paired.iter();
        paired.map(|phone| phone.key).collect::<Vec<_>>()
    });
    view().w_full().child(each(
        keys,
        |key| *key,
        move |key, _| phone(key.get_untracked(), dated),
    ))
}

/// A phone: its name over how it is, and the cell that removes it.
fn phone(key: Key, dated: bool) -> View {
    let Here { store, .. } = here();
    let clock = store.clock();
    let says = store.select(move |model| {
        // What it was last seen at is of the system's clock.
        clock.get();
        let Some(phone) = phones::paired(model, key) else {
            return Default::default();
        };
        let how = phones::how(model, phone, Store::epoch());
        let how = if dated {
            format!("{how} \u{b7} Paired {}", format::date(phone.since)).into()
        } else {
            how
        };
        (phone.name.clone().into(), how)
    });
    view()
        .w_full()
        .h(px(PHONE_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .child(info(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .justify_center()
                .tabular_nums(),
            says,
        ))
        .child(remove(key, says))
}

/// Takes the phone off the list. The first press only asks: the second one
/// means it, and a pointer that leaves does not, nor does waiting.
fn remove(key: Key, says: Memo<(SharedString, SharedString)>) -> View {
    let Here { store, .. } = here();
    let asks = signal(false);
    let press = move || {
        if asks.get_untracked() {
            store.dispatch(Message::Phones(PhoneMessage::Removed(key)));
        } else {
            asks.set(true);
            set_timeout(ASKS, move || asks.set(false));
        }
    };
    let label = move || {
        let name = says.with(|(name, _)| name.clone());
        SharedString::from(if asks.get() {
            format!("Remove {name}?")
        } else {
            format!("Remove {name}")
        })
    };
    let cell = button()
        .group()
        .w_full()
        .h_full()
        .items_center()
        .justify_center();
    view()
        .w(move || px(if asks.get() { SURE_WIDTH } else { PHONE_HEIGHT }))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(move || theme().border)
        .on_mouse_leave(move |_: &MouseEvent| asks.set(false))
        .child(
            pressable!(cell, background)
                .accessibility_label(label)
                .tooltip(hint(label))
                .on_press(press)
                .child(
                    when(asks, || {
                        text("Remove?")
                            .text_size(px(TEXT_SIZE))
                            .number_of_lines(1)
                            .text_color(move || theme().destructive)
                    })
                    .otherwise(|| glyph(Icon::Close, BAR_ICON_SIZE, Tone::Danger)),
                ),
        )
}

/// The relay of the user's own, in place of the public ones.
fn relay() -> View {
    let Here { store, .. } = here();
    let kept = store.select(|model| model.settings.phones.relay.clone());
    let typed = signal(kept.get_untracked().to_string());
    let wrong = signal(false);
    let save = move || {
        let relay = phones::relay(&typed.get_untracked());
        wrong.set(relay.is_none());
        if let Some(relay) = relay {
            typed.set(relay.to_string());
            store.dispatch(Message::Settings(SettingsMessage::PhonesRelayChosen(relay)));
        }
    };
    let changed = computed(move || kept.with(|kept| typed.with(|typed| typed.trim() != &**kept)));
    view()
        .w_full()
        .child(when(wrong, || {
            lined(warning_strip(
                "It needs an address, such as https://relay.example.com, or nothing for the \
                 public ones.",
            ))
        }))
        .child(
            label_column_row("Address")
                .child(field(
                    "Relay",
                    "Empty for the public ones",
                    typed,
                    false,
                    save,
                ))
                .child(when(changed, move || edged(accent_button("Use it", save)))),
        )
        .child(lined(strip(
            "A relay passes on what a phone and this computer tell each other only where the two \
             do not reach each other directly, and only the two can read it.",
        )))
}
