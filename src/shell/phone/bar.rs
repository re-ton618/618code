//! The bars at the top of the pages. That of the list is the "everything bar":
//! which computer it is and how that is, the search and the settings. That of
//! any other page has the cell that leads back, then the page's name.

use nsh_base::{ButtonElement, button, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::{
    BAR_HEIGHT, BAR_TEXT_MOST, NAME_SIZE, PADDING, SMALL_SIZE, TEXT_SIZE, go, rows, to_list,
};
use crate::TITLE;
use crate::model::chrome::{self, Group, Message as ChromeMessage, Others};
use crate::model::computer::Line;
use crate::model::select::{self, Counts};
use crate::model::tabs::Kind;
use crate::model::{Message, Model, ThreadId};
use crate::shell::{Here, here};
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{Icon, Tone, caption, chrome_button, chrome_cell, pressable};

const ICON_SIZE: f32 = 18.0;
/// Between "2 running" and "1 waiting".
const STATE_GAP: f32 = 8.0;
const LINE_HEIGHT: f32 = 1.3;
/// How many others want a look, and the mark before that.
const COUNT_ICON_SIZE: f32 = 14.0;
const COUNT_GAP: f32 = 4.0;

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

pub(super) fn leading(
    icon: Icon,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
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
    let here = here();
    let Here { store, window } = here;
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
                .child(icon_cell(Icon::Settings, "Settings", move || {
                    here.show(Kind::Settings);
                }))
        }),
    )
}

/// How the computer is not there, in words; none while it is.
pub(super) fn away(store: Store) -> Memo<Option<SharedString>> {
    let line = store.select(|model| Some(model.computer.as_ref()?.line.clone()));
    let since = store.moment(move || match line.get() {
        Some(Line::Away { since, .. }) => since,
        _ => 0,
    });
    computed(move || {
        Some(match line.get()? {
            Line::There(_) => return None,
            Line::Looking => "Connecting\u{2026}".into(),
            Line::Away { .. } => format!("Offline since {}", since.get()).into(),
            Line::Refused => "Not paired any more".into(),
        })
    })
}

/// Whether nothing is heard of the computer, so that all there is of it here is
/// what it told before.
pub(in crate::shell) fn is_away(model: &Model) -> bool {
    let of = model.computer.as_ref();
    of.is_some_and(|of| matches!(of.line, Line::Away { .. } | Line::Refused))
}

/// What the computer is called; the app where that is the computer's own.
pub(super) fn computers_name(model: &Model) -> SharedString {
    let paired = model.computer.as_ref().and_then(|of| of.paired.as_ref());
    paired.map_or_else(|| TITLE.into(), |of| of.name.clone().into())
}

/// What a cell does that leads to the next of a group.
const fn says_of(group: Group) -> &'static str {
    match group {
        Group::Waiting => "Show the next thread that needs you",
        _ => "Show the next thread that is done",
    }
}

/// How many other threads want a look, in the bar of `thread`: those that wait
/// for the user, else those that are done. A press goes on to the next, so
/// nobody has to go back to the list for it.
pub(super) fn next_cell(thread: ThreadId) -> impl IntoElement {
    let here = here();
    let others = here
        .store
        .select(move |model| chrome::others(model, Some(thread)));
    dynamic(move || {
        let Others { group, count, next } = others.get()?;
        let (icon, color): (_, fn() -> AdaptiveColor) = match group {
            Group::Waiting => (Icon::Warning, tokens::warning),
            _ => (Icon::Check, tokens::success),
        };
        let cell = chrome_cell(says_of(group))
            .w(px(BAR_HEIGHT))
            .gap(px(COUNT_GAP))
            .border_l_1()
            .border_color(move || theme().border)
            .on_press(move || go(here, Kind::Thread(next)))
            .child(icon.view(COUNT_ICON_SIZE).text_color(color))
            .child(
                caption(count.to_string(), SMALL_SIZE)
                    .max_font_size_multiplier(BAR_TEXT_MOST)
                    .tabular_nums()
                    .text_color(color),
            );
        Some(cell)
    })
}

/// The computer's name over how it is. A press shows the next thread that wants
/// a look, or how the two are in touch.
fn computer_cell() -> ButtonElement {
    let here = here();
    let Here { store, .. } = here;
    let name = store.select(computers_name);
    let away = away(store);
    // Those that are done ended, and the user has not looked since.
    let counts = store.select(|model| {
        let done = chrome::group(model, Group::Ended).len();
        (select::counts(model), done)
    });
    let next = store.select(|model| chrome::others(model, None));
    let small = |says: SharedString| {
        text(says)
            .text_size(px(SMALL_SIZE))
            .max_font_size_multiplier(BAR_TEXT_MOST)
            .line_height(LineHeight::Multiple(LINE_HEIGHT))
            .number_of_lines(1)
    };
    let says = dynamic(move || {
        let muted = |says: SharedString| {
            small(says)
                .text_color(move || theme().muted_foreground)
                .into_element()
        };
        if let Some(away) = away.get() {
            return Some(muted(away));
        }
        let (Counts { running, waiting }, done) = counts.get();
        if running + waiting + done == 0 {
            return Some(muted("Nothing running".into()));
        }
        let count = |count: usize, what: &str, color: fn() -> AdaptiveColor| {
            let says = SharedString::from(format!("{count} {what}"));
            (count > 0).then(|| {
                small(says)
                    .font_weight(FontWeight::SEMIBOLD)
                    .tabular_nums()
                    .text_color(color)
            })
        };
        let counts = view()
            .flex_row()
            .gap(px(STATE_GAP))
            .children(count(running, "running", || theme().primary))
            .children(count(waiting, "waiting", tokens::warning))
            .children(count(done, "done", tokens::success));
        Some(counts.into_element())
    });
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .px(px(PADDING));
    pressable!(cell, background)
        .accessibility_label(move || match next.get() {
            Some(next) => says_of(next.group).into(),
            None => SharedString::from(format!("How {} is reached", name.get())),
        })
        .on_press(move || {
            let next = next.get_untracked();
            here.show(next.map_or(Kind::Settings, |of| Kind::Thread(of.next)));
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
            rows::field("Search threads")
                .element_ref(&field)
                .value(query)
                .auto_focus(focus)
                .on_change(move |text: &str| change(text.to_owned()))
                .on_submit(move |_: &str| dismiss_keyboard())
                .return_key_type(ReturnKeyType::Search)
                .placeholder("Search titles and folders")
                .flex_1()
                .min_w(px(0.0))
                .h_full(),
        )
        .child(when(typed, move || {
            icon_cell(Icon::Close, "Clear the search", move || {
                change(String::new());
                field.focus();
            })
        }))
}
