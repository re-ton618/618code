//! What is asked as the user leaves: whether the app goes on without its
//! window, where they want to be asked that, and whether to quit though
//! agents are at work.

use nsh_base::{ButtonElement, theme};
use nsh_core::element::desktop::current_window;
use nsh_core::prelude::*;

use super::{Here, here};
use crate::TITLE;
use crate::model::Message;
use crate::model::background::{self, Asks, Choice, Message as BackgroundMessage};
use crate::ui::{ROW_HEIGHT, accent_button, button, edged, window_panel};

const MAX_WIDTH: f32 = 420.0;
const MAX_HEIGHT: f32 = 240.0;
const PADDING: f32 = 12.0;
const GAP: f32 = 6.0;
const TITLE_SIZE: f32 = 13.0;
const TEXT_SIZE: f32 = 11.0;

/// The question, while one is asked in this window.
pub(super) fn leaving() -> impl IntoElement {
    let Here { store, window } = here();
    let asks = store.select(move |model| background::asks(model, window));
    // A window that is made to ask in shows nothing over it before it is
    // open.
    let own = current_window();
    let open = computed(move || own.state().is_some());
    dynamic(move || {
        let asks = asks.get().filter(|_| open.get());
        asks.map(|asks| question(asks).into_element())
    })
}

fn question(asks: Asks) -> impl IntoElement {
    let Here { store, .. } = here();
    let answer = move |choice| {
        store.dispatch(Message::Background(BackgroundMessage::Answered(choice)));
    };
    let stay = move || answer(Choice::Stay);
    // Agents may finish while it is asked.
    let at_work = store.select(background::at_work);
    let title = match asks {
        Asks::Closing => "Keep running without a window?",
        Asks::Quitting => "Quit and stop the agents?",
    };
    let body = move |width: Memo<f32>, height: Memo<f32>| {
        // The keyboard is on what does no harm.
        let safe = element_ref();
        request_animation_frame(move |_| safe.focus());
        let quit = move || answer(Choice::Quit);
        let cells = match asks {
            Asks::Closing => vec![
                cell(button("Cancel", stay)),
                cell(button("Quit", quit)),
                cell(accent_button("Keep running", move || answer(Choice::GoOn)))
                    .element_ref(&safe),
            ],
            Asks::Quitting => vec![
                cell(button("Cancel", stay)).element_ref(&safe),
                cell(accent_button("Quit", quit)),
            ],
        };
        let cells = cells.into_iter().map(IntoElement::into_element).collect();
        panel(title, move || says(asks, at_work.get()), cells)
            .w(move || px(width.get()))
            .max_h(move || px(height.get()))
    };
    window_panel(title, stay, (MAX_WIDTH, MAX_HEIGHT), body)
}

/// The panel of a question: what is asked, what `says` more of it, and a row
/// of the `cells` that answer it.
pub(super) fn panel(
    title: &'static str,
    says: impl Fn() -> SharedString + 'static,
    cells: Vec<AnyElement>,
) -> View {
    view()
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .w_full()
                .p(px(PADDING))
                .gap(px(GAP))
                .child(
                    text(title)
                        .text_size(px(TITLE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(says)
                        .text_size(px(TEXT_SIZE))
                        .line_height(nsh_core::LineHeight::Multiple(1.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .h(px(ROW_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .border_t_1()
                .border_color(move || theme().border)
                .child(view().flex_1())
                .children(cells),
        )
}

/// A cell of the row, with its left edge. The keyboard begins on one, so its
/// ring is inside it, clear of what is beside it.
pub(super) fn cell(button: ButtonElement) -> ButtonElement {
    edged(button).focus_visible(|s| s.outline_offset(px(-1.0)))
}

/// How many agents are not done yet, if any.
pub(super) fn not_done(at_work: usize) -> Option<String> {
    match at_work {
        0 => None,
        1 => Some("1 agent is not done yet.".to_owned()),
        count => Some(format!("{count} agents are not done yet.")),
    }
}

/// What becomes of the agents.
fn says(asks: Asks, at_work: usize) -> SharedString {
    match (asks, not_done(at_work)) {
        (Asks::Closing, None) => format!(
            "Agents and terminals go on in the background. The tray icon opens the window again, \
             and so does starting {TITLE}."
        ),
        (Asks::Closing, Some(agents)) => format!(
            "{agents} The work goes on in the background, and quitting stops it. The tray icon \
             opens the window again, and so does starting {TITLE}."
        ),
        (Asks::Quitting, None) => "The agents are done by now.".to_owned(),
        (Asks::Quitting, Some(agents)) => {
            format!("{agents} Quitting cuts the work short.")
        }
    }
    .into()
}
