//! The bars at the top of the pages. That of the list is the "everything bar":
//! which computer it is and how that is, the search and the settings. That of
//! any other page has the cell that leads back, then the page's name.

use nsh_base::{ButtonElement, button, input, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::{BAR_HEIGHT, BAR_TEXT_MOST, NAME_SIZE, PADDING, SMALL_SIZE, TEXT_SIZE, to_list};
use crate::TITLE;
use crate::model::chrome::{self, Message as ChromeMessage};
use crate::model::computer::Line;
use crate::model::keybinds::Action;
use crate::model::tabs::Kind;
use crate::model::{Message, Model, select};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, pressable, selection};

const ICON_SIZE: f32 = 18.0;
/// Between "2 running" and "1 waiting".
const STATE_GAP: f32 = 8.0;
const LINE_HEIGHT: f32 = 1.3;

/// A bar with nothing in it yet.
pub(in crate::shell) fn bar() -> View {
    view()
        .w_full()
        .h(px(BAR_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
}

/// A square cell at a bar's end, with its left edge.
pub(in crate::shell) fn icon_cell(
    icon: Icon,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    square(icon, label, on_press)
        .border_l_1()
        .border_color(move || theme().border)
}

/// The cell at the start of a page's bar that leads to the list.
pub(in crate::shell) fn back_cell() -> ButtonElement {
    let here = here();
    leading(Icon::ChevronLeft, "Back", move || to_list(here))
}

fn leading(icon: Icon, label: &'static str, on_press: impl Fn() + 'static) -> ButtonElement {
    square(icon, label, on_press)
        .border_r_1()
        .border_color(move || theme().border)
}

fn square(icon: Icon, label: &'static str, on_press: impl Fn() + 'static) -> ButtonElement {
    chrome_button(icon, ICON_SIZE, label, Tone::Quiet, on_press).w(px(BAR_HEIGHT))
}

/// The page's name, which has the room the cells leave.
pub(in crate::shell) fn title(says: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .px(px(PADDING))
        .child(
            text(says)
                .text_size(px(NAME_SIZE))
                .max_font_size_multiplier(BAR_TEXT_MOST)
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
}

/// The bar of the list. The search lies over all of it while it is open.
pub(super) fn everything() -> View {
    let Here { store, window } = here();
    let searches = store.peek(|model| chrome::searches(model, window));
    let searching = signal(searches);
    // Opened by a press it has the keyboard; one that was left open does not.
    let pressed = signal(false);
    bar().child(
        when(searching, move || {
            search(searching, pressed.get_untracked())
        })
        .otherwise(move || {
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex_row()
                .child(computer_cell())
                .child(icon_cell(Icon::Search, "Search threads", move || {
                    pressed.set(true);
                    searching.set(true);
                }))
                .child(icon_cell(Icon::Settings, "Settings", settings()))
        }),
    )
}

fn settings() -> impl Fn() + 'static {
    let here = here();
    move || here.show(Kind::Settings)
}

/// How the computer is, in the words under its name.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum State {
    Threads(select::Counts),
    Looking,
    /// Since then.
    Away(crate::model::Millis),
    Refused,
}

pub(super) fn state(model: &Model) -> State {
    match model.computer.as_ref().map(|of| &of.line) {
        None | Some(Line::There(_)) => State::Threads(select::counts(model)),
        Some(Line::Looking) => State::Looking,
        Some(Line::Away { since, .. }) => State::Away(*since),
        Some(Line::Refused) => State::Refused,
    }
}

/// What the computer is called; the app where that is the computer's own.
pub(super) fn computers_name(model: &Model) -> SharedString {
    let paired = model.computer.as_ref().and_then(|of| of.paired.as_ref());
    paired.map_or_else(|| TITLE.into(), |of| of.name.clone().into())
}

/// The computer's name over how it is. A press shows the next thread that
/// waits, or how the two are in touch.
fn computer_cell() -> ButtonElement {
    let here = here();
    let Here { store, window } = here;
    let name = store.select(computers_name);
    let state = store.select(state);
    let since = store.moment(move || match state.get() {
        State::Away(since) => since,
        _ => 0,
    });
    let small = |says: SharedString| {
        text(says)
            .text_size(px(SMALL_SIZE))
            .max_font_size_multiplier(BAR_TEXT_MOST)
            .line_height(LineHeight::Multiple(LINE_HEIGHT))
            .number_of_lines(1)
    };
    let says = dynamic(move || {
        let state = state.get();
        let muted = |says: SharedString| {
            small(says)
                .text_color(move || theme().muted_foreground)
                .into_element()
        };
        Some(match state {
            State::Threads(counts) if counts == select::Counts::default() => {
                muted("Nothing running".into())
            }
            State::Threads(counts) => {
                let count = |count: usize, what: &str, color: fn() -> AdaptiveColor| {
                    let says = SharedString::from(format!("{count} {what}"));
                    (count > 0).then(|| {
                        small(says)
                            .font_weight(FontWeight::SEMIBOLD)
                            .tabular_nums()
                            .text_color(color)
                    })
                };
                view()
                    .flex_row()
                    .gap(px(STATE_GAP))
                    .children(count(counts.running, "running", || theme().primary))
                    .children(count(counts.waiting, "waiting", tokens::warning))
                    .into_element()
            }
            State::Looking => muted(format!("Looking for {}\u{2026}", name.get()).into()),
            State::Away(_) => muted(format!("Offline since {}", since.get()).into()),
            State::Refused => muted("Not paired any more".into()),
        })
    });
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .px(px(PADDING));
    pressable!(cell, background)
        .accessibility_label(move || match state.get() {
            State::Threads(counts) if counts.waiting > 0 => {
                SharedString::from("Show the next thread that needs you")
            }
            _ => format!("How {} is reached", name.get()).into(),
        })
        .on_press(move || {
            if store.peek(|model| select::counts(model).waiting) > 0 {
                store.press(window, Action::NextWaiting);
            } else {
                here.show(Kind::Settings);
            }
        })
        .child(
            text(move || name.get())
                .text_size(px(TEXT_SIZE))
                .max_font_size_multiplier(BAR_TEXT_MOST)
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(LineHeight::Multiple(LINE_HEIGHT))
                .number_of_lines(1),
        )
        .child(says)
}

/// The search over the bar's width: the list has only what fits it. Left, all
/// of it is there again.
fn search(open: Signal<bool>, focus: bool) -> View {
    let Here { store, window } = here();
    let query = store.select(move |model| chrome::search(model, window).to_owned());
    let change = move |text: String| {
        store.dispatch(Message::Chrome(ChromeMessage::SearchChanged(window, text)));
    };
    let leave = move || {
        change(String::new());
        dismiss_keyboard();
        open.set(false);
    };
    on_back_press(move || {
        leave();
        true
    });
    let typed = computed(move || query.with(|query| !query.is_empty()));
    let field = element_ref();
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .bg(move || theme().popover)
        .child(leading(Icon::ChevronLeft, "Leave the search", leave))
        .child(
            input()
                .element_ref(&field)
                .label("Search threads")
                .value(query)
                .auto_focus(focus)
                .on_change(move |text: &str| change(text.to_owned()))
                .on_submit(move |_: &str| dismiss_keyboard())
                .return_key_type(ReturnKeyType::Search)
                .placeholder("Search titles and folders")
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().popover))
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .px(px(PADDING))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
        .child(when(typed, move || {
            icon_cell(Icon::Close, "Clear the search", move || {
                change(String::new());
                field.focus();
            })
        }))
}
