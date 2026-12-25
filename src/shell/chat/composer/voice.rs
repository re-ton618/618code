//! Speaking a message: the microphone's cell among the composer's, and the
//! strip over the field that tells what is heard, or why nothing is.
//!
//! ```text
//! │ ▂▅▃▇▄▂  7s  and what the label says is                     │ × │  28
//! ```
//!
//! How loud it is and the words so far come many times a second: they are
//! read through [`crate::store::Store::speech`], and nothing but their own
//! views is drawn again.

use nsh_base::{TooltipElement, theme, tooltip};
use nsh_core::prelude::*;

use super::cell;
use super::strips::{STRIP_GAP, padding_x, remove_icon_size, strip_height, strip_text_size};
use crate::model::chrome::{Category, Message as ChromeMessage};
use crate::model::keybinds::{APPLE, Action, OS};
use crate::model::tabs::Kind;
use crate::model::voice::engines::{self, Engine, Message as EngineMessage, Place, Ready};
use crate::model::voice::{self, LEVELS, Message as VoiceMessage, Stage, Strip};
use crate::model::{Message, Millis, Model, ThreadId};
use crate::shell::parts::{BAR_CELL_WIDTH, live_square};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, accent_button, button, chrome_button, chrome_cell, edged, hint};

/// The bars that tell how loud it is, a level each.
const BAR_WIDTH: f32 = 2.0;
const BAR_GAP: f32 = 2.0;
const BARS_HEIGHT: f32 = 16.0;
/// What a bar has of that height where nothing is heard.
const LEAST_BAR: f32 = 0.125;
/// Speech is some 0.05 to 0.4 loud: as its root, times this, it fills them.
const LOUDNESS: f32 = 1.5;
/// Fits "4m 59s".
const TIME_WIDTH: f32 = 38.0;
/// The most letters of the words that are laid out: only their end shows.
const MOST_LETTERS: usize = 400;

/// Listens, and stops. While the microphone opens and while the last words
/// are written down it tells that it works; the strip has the way out then,
/// so that a press too many undoes nothing.
pub(super) fn mic_cell(thread: ThreadId) -> AnyElement {
    let Here { store, .. } = here();
    let on = store.select(|model| model.settings.voice.on);
    let stage = store.select(move |model| voice::stage(model, thread));
    let keys = store.select(|model| {
        let keys = model.settings.keybinds.keystroke(Action::Dictate)?;
        Some(keys.label(OS, APPLE))
    });
    let press = move || store.dispatch(Message::Voice(VoiceMessage::Pressed(thread)));
    let tells = move |what: &'static str, how: &'static str| {
        under(move || {
            let keys = keys.get().map(|keys| format!(" \u{b7} {keys}{how}"));
            SharedString::from(format!("{what}{}", keys.unwrap_or_default()))
        })
    };
    let works = |label: &'static str| {
        chrome_cell(label)
            .w(px(BAR_CELL_WIDTH))
            .border_l_1()
            .border_color(move || theme().border)
            .tooltip(under(label))
            .child(live_square())
            .into_element()
    };
    when(on, move || {
        dynamic(move || match stage.get() {
            None => cell(Icon::Microphone, "Speak a message", Tone::Quiet, press)
                .tooltip(tells("Speak a message", ", or hold it while you speak"))
                .into_element(),
            Some(Stage::Starting) => works("Opening the microphone"),
            Some(Stage::Recording) => cell(Icon::Stop, "Stop listening", Tone::Accent, press)
                .bg(tokens::chosen_tint)
                .tooltip(tells("Stop, and put the words in the message", ""))
                .into_element(),
            Some(Stage::Finishing) => works("Writing it down"),
        })
    })
    .into_element()
}

/// What the cell's tooltip says, under it: over it, it would hide the words
/// from a pointer that rests where it pressed.
fn under(said: impl IntoReactive<SharedString>) -> TooltipElement {
    tooltip().placement(Placement::Bottom).child(hint(said))
}

/// What is told of speaking to the thread; nothing where there is nothing.
pub(super) fn strip(thread: ThreadId) -> AnyElement {
    let here = here();
    let Here { store, .. } = here;
    let shown = store.select(move |model| voice::strip(model, thread));
    dynamic(move || {
        let shown = shown.get();
        untracked(|| {
            Some(match shown? {
                Strip::Starting => row()
                    .child(says("Opening the microphone\u{2026}"))
                    .child(leave(thread, "Discard")),
                Strip::Recording { since } => row()
                    .label("Listening")
                    .child(bars(thread, || theme().primary))
                    .child(time(Some(since)))
                    .child(words(thread, "Listening\u{2026}"))
                    .child(leave(thread, "Discard")),
                // The words stay where they are.
                Strip::Finishing => row()
                    .child(bars(thread, tokens::text_faint))
                    .child(time(None))
                    .child(words(thread, "Writing it down\u{2026}"))
                    .child(leave(thread, "Discard")),
                Strip::Setup => setup(thread),
                Strip::Failed(why) => row()
                    .bg(tokens::failed_tint)
                    .child(says(why).text_color(move || theme().destructive))
                    .child(other(here, SETTINGS))
                    .child(leave(thread, "Dismiss")),
                Strip::Long => row()
                    .child(says(
                        "Stopped after 5 minutes. The words are in the message.",
                    ))
                    .child(leave(thread, "Dismiss")),
                Strip::Early => row()
                    .child(says(
                        "The microphone was not open yet. Hold the key until it listens.",
                    ))
                    .child(leave(thread, "Dismiss")),
                Strip::Silence => row()
                    .child(says("Nothing was heard."))
                    .child(leave(thread, "Dismiss")),
            })
        })
    })
    .into_element()
}

/// A strip as the others over the field, the last cell of which is
/// [`leave`].
fn row() -> View {
    view()
        .w_full()
        .h(px(strip_height() + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .border_b_1()
        .border_color(move || theme().border)
}

/// Drops what is spoken, or what is told of it.
fn leave(thread: ThreadId, label: &'static str) -> impl IntoElement {
    let Here { store, .. } = here();
    edged(chrome_button(
        Icon::Close,
        remove_icon_size(),
        label,
        Tone::Danger,
        move || store.dispatch(Message::Voice(VoiceMessage::Discarded(thread))),
    ))
    .w(px(strip_height() + CHROME_BORDER_WIDTH))
    .tooltip(hint(label))
}

/// What the strip says, in a line that is told whole on hover.
fn says(what: impl Into<SharedString>) -> Text {
    let what: SharedString = what.into();
    text(what.clone())
        .flex_1()
        .min_w(px(0.0))
        .px(px(padding_x()))
        .text_size(px(strip_text_size()))
        .number_of_lines(1)
        .text_color(move || theme().muted_foreground)
        .tooltip(hint(what))
}

/// How loud it was lately, the last at the right.
fn bars(thread: ThreadId, color: fn() -> AdaptiveColor) -> View {
    let Here { store, .. } = here();
    let bar = |at: usize| {
        let share = store.speech(thread, move |of| {
            (of.levels[at].max(0.0).sqrt() * LOUDNESS).clamp(LEAST_BAR, 1.0)
        });
        view()
            .w(px(BAR_WIDTH))
            .h(px(BARS_HEIGHT))
            .scale_y(move || share.get().max(LEAST_BAR))
            .bg(color)
    };
    view()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(BAR_GAP))
        .pl(px(padding_x()))
        .children((0..LEVELS).map(bar))
}

/// How long it listens, or the room of it.
fn time(since: Option<Millis>) -> Text {
    let Here { store, .. } = here();
    let elapsed = store.elapsed(move || since);
    text(move || elapsed.get())
        .w(px(TIME_WIDTH))
        .flex_shrink_0()
        .ml(px(STRIP_GAP))
        .text_size(px(strip_text_size()))
        .number_of_lines(1)
        .tabular_nums()
        .text_color(move || theme().muted_foreground)
}

/// The words so far, the last of them in sight; `none` before there are any.
fn words(thread: ThreadId, none: &'static str) -> View {
    let Here { store, .. } = here();
    let words = store.speech(thread, |of| last_letters(&of.words));
    let some = computed(move || words.with(|words| !words.is_empty()));
    view()
        .flex_1()
        .min_w(px(0.0))
        .mx(px(padding_x()))
        .flex_row()
        .justify_end()
        .overflow_hidden()
        .child(
            // As wide as the room at least: a few words begin at its start.
            text(move || if some.get() { words.get() } else { none.into() })
                .flex_shrink_0()
                .min_w(relative(1.0))
                .text_size(px(strip_text_size()))
                .number_of_lines(1)
                .text_color(move || {
                    if some.get() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn last_letters(words: &str) -> SharedString {
    let from = words.char_indices().rev().nth(MOST_LETTERS - 1);
    words[from.map_or(0, |(at, _)| at)..].to_owned().into()
}

const SETTINGS: &str = "Voice settings";

/// What there is to have before one can speak.
#[derive(Debug, Clone, PartialEq)]
struct Setup {
    says: SharedString,
    /// What a press takes the engine of this selector with.
    take: Option<(&'static str, SharedString)>,
    /// What leads to the settings, where they help.
    choose: Option<&'static str>,
}

fn setup_of(model: &Model) -> Setup {
    let chosen = engines::in_use(model);
    let Some(engine) = chosen.or_else(|| engines::suggested(model)) else {
        return Setup {
            says: "Nothing is set up yet to write down speech.".into(),
            take: None,
            choose: Some(SETTINGS),
        };
    };
    let Engine {
        selector,
        name,
        place,
        ready,
        ..
    } = engine;
    let place = match place {
        Place::Here => "stays on this computer".to_owned(),
        Place::Cloud(whose) => format!("your voice goes to {whose}"),
    };
    let take = |label| Some((label, selector.clone()));
    let (says, take) = match ready {
        Ready::Yes if chosen.is_some() => {
            let says = format!("{name} is ready. Press the microphone to speak.");
            (says, None)
        }
        Ready::Yes => (format!("{name} \u{b7} {place}"), take("Use")),
        Ready::Missing(size) => {
            let says = format!("{name} \u{b7} {size} MB \u{b7} {place}");
            (says, take("Download"))
        }
        Ready::Downloading(Some(share)) => {
            let percent = (share * 100.0).round();
            (format!("Downloading {name} \u{b7} {percent}%"), None)
        }
        Ready::Downloading(None) => (format!("Downloading {name}\u{2026}"), None),
        Ready::NeedsKey => (format!("{name} needs a key."), None),
        Ready::Failed(why) => (format!("{name}: {why}"), take("Try again")),
    };
    Setup {
        says: says.into(),
        choose: match ready {
            Ready::NeedsKey => Some(SETTINGS),
            _ => take.is_some().then_some("Other options"),
        },
        take,
    }
}

/// Offers an engine and tells how far it is. It does not begin to listen by
/// itself once that is there.
fn setup(thread: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let setup = store.select(setup_of);
    let line = computed(move || setup.with(|setup| setup.says.clone()));
    let take = computed(move || setup.with(|setup| setup.take.clone()));
    let choose = computed(move || setup.with(|setup| setup.choose));
    row()
        .child(dynamic(move || says(line.get())))
        .child(dynamic(move || {
            let (label, engine) = take.get()?;
            let take = move || {
                let take = EngineMessage::Take(engine.clone());
                store.dispatch(Message::Voice(VoiceMessage::Engines(take)));
            };
            Some(edged(accent_button(label, take)))
        }))
        .child(dynamic(move || {
            choose.get().map(|label| other(here, label))
        }))
        .child(leave(thread, "Dismiss"))
}

/// Opens the Voice page of the settings.
fn other(here: Here, label: &'static str) -> impl IntoElement {
    edged(button(label, move || {
        here.dispatch(Message::Chrome(ChromeMessage::CategoryPressed(
            Category::Voice,
        )));
        here.show(Kind::Settings);
    }))
}
