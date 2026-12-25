//! Voice: whether the message box has a microphone, which one it is and
//! what is spoken; then what turns that into text, on this computer or at a
//! provider, whose key is given here.

mod engine;
mod key;
mod server;

pub(super) use key::field;
use nsh_base::theme;
use nsh_core::prelude::*;

use super::picker::picker;
use super::{CELL_PADDING, TEXT_SIZE};
use crate::model::catalog::Asked;
use crate::model::settings::{ANY_LANGUAGE, Message as SettingsMessage};
use crate::model::voice::Message as VoiceMessage;
use crate::model::voice::engines::{self, Hears, Message as EngineMessage, Place, YOUR_SERVER};
use crate::model::{Message, Model};
use crate::shell::{Here, here};
use crate::store::Store;
use crate::ui::{
    accent_button, choice, edged, label_column_row, section_title, strip, warning_strip,
};

/// The languages an engine can be told, by the codes the engines have for
/// them.
const LANGUAGES: [(&str, &str); 32] = [
    (ANY_LANGUAGE, "Automatic"),
    ("en", "English"),
    ("ar", "Arabic"),
    ("bg", "Bulgarian"),
    ("zh", "Chinese"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("no", "Norwegian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sk", "Slovak"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
];

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let providers = store.select(engines::providers);
    view()
        .w_full()
        .child(section_title("Microphone"))
        .child(button_row())
        .child(microphone_row())
        .child(language_row())
        .child(section_title("On this computer"))
        .child(on_this_computer())
        .child(each(
            providers,
            |name| name.clone(),
            |name, _| provider(name.get_untracked()),
        ))
        .child(server::section())
}

fn tell(store: Store, message: EngineMessage) {
    store.dispatch(Message::Voice(VoiceMessage::Engines(message)));
}

/// A strip with the line under it that a block of a page owns.
fn lined(strip: View) -> View {
    strip.border_b_1().border_color(move || theme().border)
}

fn button_row() -> View {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.voice.on);
    let turn = move |on| store.dispatch(Message::Settings(SettingsMessage::VoiceTurned(on)));
    let of = move |label, shown| choice(label, move || on.get() == shown, move || turn(shown));
    label_column_row("Button")
        .child(of("In the message box", true))
        .child(of("Hidden", false))
}

fn microphone_row() -> View {
    let Here { store, .. } = here();
    let chosen = store.select(|model| model.settings.voice.microphone.clone());
    let all = store.select(|model| {
        let found = &model.voice.engines.microphones;
        let mut all = vec![(SharedString::default(), "System default".into())];
        all.extend(found.iter().map(|of| (of.id.clone(), of.name.clone())));
        let chosen = &model.settings.voice.microphone;
        if !all.iter().any(|(id, _)| id == chosen) {
            all.push((chosen.clone(), format!("{chosen} (not connected)").into()));
        }
        all
    });
    let choose = move |id| {
        store.dispatch(Message::Settings(SettingsMessage::MicrophoneChosen(id)));
    };
    label_column_row("Input").child(dynamic(move || {
        let all = all.get();
        untracked(|| {
            picker("Microphone", all, move || chosen.get(), choose)
                .flex_1()
                .into_element()
        })
    }))
}

/// The language, where the engine in use can be told one.
fn language_row() -> View {
    let Here { store, .. } = here();
    let chosen = store.select(|model| model.settings.voice.language.clone());
    let hears = store.select(|model| engines::in_use(model).map(|of| of.hears));
    let choose = move |language| {
        store.dispatch(Message::Settings(SettingsMessage::LanguageChosen(language)));
    };
    label_column_row("Language").child(dynamic(move || match hears.get() {
        Some(Hears::English) => says("English only, with the engine in use").into_element(),
        Some(Hears::Itself) => says("The engine in use finds out by itself").into_element(),
        Some(Hears::Told) | None => untracked(|| {
            let all = LANGUAGES.map(|(code, name)| (code.into(), name.into()));
            picker("Language", all.into(), move || chosen.get(), choose)
                .flex_1()
                .into_element()
        }),
    }))
}

/// A cell of a row that only says something.
pub(super) fn says(said: impl Into<SharedString>) -> View {
    let said: SharedString = said.into();
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .px(px(CELL_PADDING))
        .justify_center()
        .border_l_1()
        .border_color(move || theme().border)
        .child(
            text(said)
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
}

fn on_this_computer() -> View {
    let Here { store, .. } = here();
    let asked = store.select(|model| model.voice.engines.asked.clone());
    let about = store.select(|model| -> SharedString {
        let start = engines::suggested(model).filter(|_| model.settings.voice.engine.is_empty());
        match start {
            Some(engine) => format!(
                "Choose what turns your words into text. {} is a good start.",
                engine.name
            )
            .into(),
            None => "What you say to these stays on this computer.".into(),
        }
    });
    view()
        .w_full()
        .child(dynamic(move || {
            let asked = asked.get();
            untracked(|| match asked {
                Asked::Waiting => lined(strip("Asking OMP for its engines\u{2026}")),
                Asked::Failed(why) => failed(&why),
                Asked::Told => lined(strip(move || about.get())),
            })
            .into_element()
        }))
        .child(engines_of(|place| *place == Place::Here))
}

fn failed(why: &str) -> View {
    let Here { store, .. } = here();
    let ask = accent_button("Ask again", move || tell(store, EngineMessage::Wanted));
    view()
        .w_full()
        .child(lined(warning_strip(format!(
            "OMP did not tell which engines there are. {why}"
        ))))
        .child(label_column_row("Engines").child(edged(ask)))
}

/// A row for each engine that is at such a place.
fn engines_of(is: impl Fn(&Place) -> bool + 'static) -> View {
    let Here { store, .. } = here();
    let selectors = store.select(move |model: &Model| {
        let here = engines::all(model).filter(|of| is(&of.place));
        here.map(|of| of.selector.clone()).collect::<Vec<_>>()
    });
    view().w_full().child(each(
        selectors,
        |selector| selector.clone(),
        |selector, _| engine::row(selector.get_untracked()),
    ))
}

/// A provider: that the sound goes there, its engines once OMP has a key,
/// and the key.
fn provider(name: SharedString) -> View {
    let Here { store, .. } = here();
    let of = name.clone();
    let has_key = store.select(move |model| engines::has_key(model, &of));
    let of = name.clone();
    let about = move || -> SharedString {
        let sent = format!("What you say to these is sent to {of}, which bills you for it.");
        match has_key.get() {
            true => sent.into(),
            false => format!(
                "Give a key to use its engines. What you say to them is sent to {of}, which bills \
                 you for it. OMP keeps the key, and its agents can use it too."
            )
            .into(),
        }
    };
    let keyed = engines::KEYED.iter().find(|(_, of)| *name == **of);
    let at = name.clone();
    view()
        .w_full()
        .child(section_title(name.clone()))
        .child(lined(strip(about)))
        .child(engines_of(
            move |place| matches!(place, Place::Cloud(of) if *of == at),
        ))
        .children(keyed.map(|(id, name)| key::row(id, name)))
}

/// The engine of the user's own server.
fn own_engine() -> View {
    engines_of(|place| matches!(place, Place::Cloud(of) if *of == *YOUR_SERVER))
}
