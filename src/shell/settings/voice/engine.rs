//! An engine in the list: what it is called and good at, whether it is
//! there, and what can be done about it. While it downloads, a line at the
//! foot of the row fills.

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use super::{lined, tell};
use crate::model::voice::engines::{self, Engine, Message as EngineMessage, Place, Ready};
use crate::shell::settings::{CELL_PADDING, TEXT_SIZE};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{self, ROW_HEIGHT, accent_button, edged, hint, progress, warning_strip};

const ABOUT_TEXT_SIZE: f32 = 10.0;
/// The two cells at the end, as wide in every row.
const STATE_WIDTH: f32 = 88.0;
const ACTION_WIDTH: f32 = 84.0;

/// What a press of the last cell does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Use,
    Download,
    TryAgain,
    Cancel,
}

pub(super) fn row(selector: SharedString) -> View {
    let Here { store, .. } = here();
    let of = selector.clone();
    let engine = store.select(move |model| engines::engine(model, &of).cloned());
    let of = selector.clone();
    let used = store.select(move |model| model.settings.voice.engine == of);
    let of = selector.clone();
    let its_turn = store.select(move |model| engines::downloads_now(model, &of));
    let of = selector.clone();
    let first = store.select(move |model| {
        let start = engines::suggested(model).filter(|_| model.settings.voice.engine.is_empty());
        start.is_some_and(|start| start.selector == of)
    });
    let is = move |read: fn(&Engine) -> SharedString| {
        move || engine.with(|engine| engine.as_ref().map(read).unwrap_or_default())
    };
    let share = computed(move || {
        engine.with(|engine| match engine.as_ref().map(|of| &of.ready) {
            Some(Ready::Downloading(share)) => Some(share.unwrap_or(0.0)),
            _ => None,
        })
    });
    let why = computed(move || {
        engine.with(|engine| match engine.as_ref().map(|of| &of.ready) {
            Some(Ready::Failed(why)) => Some(why.clone()),
            _ => None,
        })
    });
    let state = computed(move || {
        let its_turn = its_turn.get();
        engine.with(|engine| {
            engine
                .as_ref()
                .map(|of| state(of, its_turn))
                .unwrap_or_default()
        })
    });
    let of = selector.clone();
    let offered = store.select(move |model| engines::is_offered(model, &of));
    let action = computed(move || {
        let ready = engine.with(|engine| engine.as_ref().map(|of| of.ready.clone()));
        action(&ready?, used.get()).filter(|_| offered.get())
    });

    // One that is gone, or wants a key, is chosen but of no use.
    let in_use = computed(move || {
        let there = engine.with(|of| of.as_ref().is_some_and(|of| of.ready == Ready::Yes));
        used.get() && there
    });

    let words = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .px(px(CELL_PADDING))
        .justify_center()
        .tooltip(hint(is(|of| match of.about.is_empty() {
            true => of.name.clone(),
            false => format!("{}. {}", of.name, of.about).into(),
        })))
        .child(
            text(is(|of| of.name.clone()))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if used.get() {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                }),
        )
        .child(when(
            move || engine.with(|of| of.as_ref().is_some_and(|of| !of.about.is_empty())),
            move || {
                text(is(|of| of.about.clone()))
                    .text_size(px(ABOUT_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground)
            },
        ));
    let row = view()
        .w_full()
        .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::Group)
        .label(is(|of| of.name.clone()))
        .style_when(used, |s| s.bg(tokens::chosen_tint))
        .child(words)
        .child(when(
            move || state.with(|state| !state.is_empty()),
            move || cell(STATE_WIDTH).child(line(move || state.get(), || theme().muted_foreground)),
        ))
        .child(dynamic(move || {
            let (action, in_use, first) = (action.get(), in_use.get(), first.get());
            let selector = selector.clone();
            untracked(|| match action {
                Some(action) => pressed(action, first, selector).into_element(),
                None if in_use => cell(ACTION_WIDTH)
                    .child(line(|| "In use".into(), || theme().primary))
                    .into_element(),
                None => cell(ACTION_WIDTH).into_element(),
            })
        }))
        .child(when(
            move || its_turn.get() && share.with(Option::is_some),
            move || {
                let share = computed(move || share.get().unwrap_or(0.0));
                progress(share, computed(|| false))
                    .absolute()
                    .left(px(0.0))
                    .bottom(px(0.0))
            },
        ));
    view().w_full().child(row).child(dynamic(move || {
        why.get()
            .map(|why| lined(warning_strip(why)).into_element())
    }))
}

fn cell(width: f32) -> View {
    view()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_l_1()
        .border_color(move || theme().border)
}

fn line(
    says: impl Fn() -> SharedString + 'static,
    color: impl Fn() -> AdaptiveColor + 'static,
) -> Text {
    text(says)
        .text_size(px(TEXT_SIZE))
        .tabular_nums()
        .number_of_lines(1)
        .text_color(color)
}

fn pressed(action: Action, first: bool, selector: SharedString) -> ButtonElement {
    let Here { store, .. } = here();
    let (label, message): (_, fn(SharedString) -> EngineMessage) = match action {
        Action::Use => ("Use", EngineMessage::Take),
        Action::Download => ("Download", EngineMessage::Take),
        Action::TryAgain => ("Try again", EngineMessage::Take),
        Action::Cancel => ("Cancel", EngineMessage::Cancel),
    };
    let press = move || tell(store, message(selector.clone()));
    let cell = if first {
        accent_button(label, press)
    } else {
        ui::button(label, press)
    };
    edged(cell).w(px(ACTION_WIDTH)).justify_center()
}

/// Whether it is there, in a word or a figure. That of a provider's is not
/// known before it is used: a key may be wrong.
fn state(engine: &Engine, its_turn: bool) -> SharedString {
    match &engine.ready {
        Ready::Yes if engine.place == Place::Here => "Ready".into(),
        Ready::Yes => SharedString::default(),
        Ready::Missing(0) => "Not here yet".into(),
        Ready::Missing(megabytes) => format!("{megabytes} MB").into(),
        Ready::Downloading(_) if !its_turn => "Waits".into(),
        Ready::Downloading(None) => "Downloading".into(),
        Ready::Downloading(Some(share)) => format!("{}%", (share * 100.0).round()).into(),
        Ready::NeedsKey => "Needs a key".into(),
        Ready::Failed(_) => "Failed".into(),
    }
}

fn action(ready: &Ready, used: bool) -> Option<Action> {
    match ready {
        Ready::Yes if used => None,
        Ready::Yes => Some(Action::Use),
        Ready::Missing(_) => Some(Action::Download),
        Ready::Downloading(_) => Some(Action::Cancel),
        Ready::Failed(_) => Some(Action::TryAgain),
        Ready::NeedsKey => None,
    }
}
