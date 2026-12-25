//! The panel a window shows a terminal in: in its middle, over everything
//! but the bar at the bottom, which tells of an open microphone, with a cell
//! for each terminal there is along its top. It is there to have a look, or to
//! type a command, and then out of the way again: a press outside it hides it,
//! on the bar too ([`over_bar`]), and what runs in it goes on.
//!
//! Escape is not among what hides it: that belongs to the program.

mod keys;
mod screen;

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use self::screen::screen;
use super::parts::{BAR_HEIGHT, BAR_ICON_SIZE, MARK_SIZE, STRIP_HEIGHT, square};
use super::{Here, REGION_GAP, WINDOW_PADDING, here};
use crate::model::Message;
use crate::model::keybinds::{APPLE, Action, OS};
use crate::model::terminals::{self, Line, Mark, Message as TerminalMessage, TerminalId};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_button, glyph, hint, pressable, strip as said};

/// What the panel takes of the window, and what it takes at the least where
/// the window has it.
const SHARE: (f32, f32) = (0.7, 0.62);
const LEAST: (f32, f32) = (720.0, 420.0);
/// The bar at the bottom, with what is under it.
const UNDER: f32 = BAR_HEIGHT + WINDOW_PADDING;
/// What the window shows through the backdrop: more than under a dialog, as
/// the threads go on behind it and may be worth a look.
const BACKDROP_OPACITY: f32 = 0.45;
/// A terminal's cell, which gets smaller where there are many.
const CELL_WIDTH: f32 = 190.0;
const LEAST_CELL: f32 = 64.0;
const CELL_PADDING: f32 = 12.0;
const TEXT_SIZE: f32 = 11.0;
const MARK_GAP: f32 = 7.0;
/// The cell that ends it, and as it asks whether to.
const END_WIDTH: f32 = 24.0;
const ASKS_WIDTH: f32 = 44.0;
const END_ICON_SIZE: f32 = 10.0;

/// The panel, while the window shows a terminal.
pub(super) fn panel() -> impl IntoElement {
    let Here { store, window } = here();
    let shows = store.select(move |model| terminals::shown(model, window).is_some());
    when(shows, over)
}

fn over() -> View {
    let Here { store, window } = here();
    let send = move |message| store.dispatch(Message::Terminals(message));
    let room = signal((0.0f32, 0.0f32));
    let zero = px(0.0);
    view()
        .absolute()
        .top(zero)
        // The bar stays as it is.
        .bottom(px(UNDER))
        .left(zero)
        .right(zero)
        .items_center()
        .on_layout(move |frame: &Bounds<Points>| {
            room.set((frame.size.width.0, frame.size.height.0 + UNDER));
        })
        .child(
            button()
                .absolute()
                .top(zero)
                .bottom(zero)
                .left(zero)
                .right(zero)
                // The keyboard has the way out in a key.
                .focusable(false)
                .bg(move || theme().background.opacity(BACKDROP_OPACITY))
                .accessibility_label("Hide the terminal")
                .on_press(move || send(TerminalMessage::Hidden(window))),
        )
        .child(
            view()
                .w(move || px(fit(room.get().0, SHARE.0, LEAST.0)))
                .mt(move || px(down(room.get().1).0))
                .h(move || px(down(room.get().1).1))
                .bg(move || theme().background)
                .border_1()
                .border_color(move || theme().border)
                .role(AccessibilityRole::Dialog)
                .label("Terminal")
                .child(strip())
                .child(trouble())
                .child(body()),
        )
}

/// Over the cells of the bar while a terminal shows: a press on one hides
/// that, and does nothing else. The microphone's cell lies over this.
pub(super) fn over_bar() -> impl IntoElement {
    let Here { store, window } = here();
    let shows = store.select(move |model| terminals::shown(model, window).is_some());
    when(shows, move || {
        let zero = px(0.0);
        view()
            .absolute()
            .top(zero)
            .bottom(zero)
            .left(zero)
            .right(zero)
            .label("Over the bar")
            // The backdrop is what says so.
            .focusable(false)
            .accessibility_elements_hidden(true)
            .on_press(move || {
                store.dispatch(Message::Terminals(TerminalMessage::Hidden(window)));
            })
    })
}

/// What the panel has along one side of a window that has `room` there.
fn fit(room: f32, share: f32, least: f32) -> f32 {
    let most = (room - 2.0 * WINDOW_PADDING).max(0.0);
    (room * share).max(least).min(most)
}

/// Where the panel begins in a window this tall, and how tall it is: in its
/// middle, or higher where it would come over the bar at the bottom.
fn down(room: f32) -> (f32, f32) {
    let end = room - UNDER - REGION_GAP;
    let height = fit(room, SHARE.1, LEAST.1).min((end - WINDOW_PADDING).max(0.0));
    let top = ((room - height) / 2.0).min(end - height);
    (top.max(0.0), height)
}

/// Why the last one did not start, where another is shown.
fn trouble() -> impl IntoElement {
    let Here { store, .. } = here();
    let why = store.select(terminals::trouble);
    when(
        move || why.with(Option::is_some),
        move || {
            said(move || why.get().unwrap_or_default())
                .bg(tokens::failed_tint)
                .border_b_1()
                .border_color(move || theme().border)
        },
    )
}

/// The screen of the terminal that is shown, made anew as another is.
fn body() -> impl IntoElement {
    let Here { store, window } = here();
    let shown = store.select(move |model| terminals::shown(model, window));
    dynamic(move || {
        let shown = shown.get();
        untracked(|| shown.and_then(screen))
    })
}

/// The terminals, then the cell that starts one and, at the end, the one
/// that hides the panel.
fn strip() -> View {
    let Here { store, window } = here();
    let send = move |message| store.dispatch(Message::Terminals(message));
    let all = store.select(terminals::all);
    let border = move || theme().border;
    let cell = move |icon, label, says: &'static str, action, press: TerminalMessage| {
        let keys = store.select(move |model| {
            let keystroke = model.settings.keybinds.keystroke(action);
            // Not one the shell gets.
            let works = keystroke.filter(|&of| terminals::takes(action, of));
            works.map(|keystroke| keystroke.label(OS, APPLE))
        });
        chrome_button(icon, BAR_ICON_SIZE, label, Tone::Quiet, move || {
            send(press.clone());
        })
        .focusable(false)
        .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .border_color(border)
        .tooltip(hint(move || {
            keys.with(|keys| match keys {
                Some(keys) => SharedString::from(format!("{says} \u{b7} {keys}")),
                None => says.into(),
            })
        }))
    };
    view()
        .w_full()
        .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .overflow_hidden()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(each(all, |id| *id, |id, _| tab(id.get_untracked())))
        .child(
            cell(
                Icon::Add,
                "New terminal",
                "New terminal",
                Action::OpenTab,
                TerminalMessage::Wanted(window),
            )
            .border_r_1(),
        )
        .child(view().flex_1())
        .child(
            cell(
                Icon::Minimize,
                "Hide",
                "Hide, it goes on",
                Action::ToggleTerminal,
                TerminalMessage::Hidden(window),
            )
            .border_l_1()
            // Where the strip is full its line is the one before it.
            .ml(px(-CHROME_BORDER_WIDTH)),
        )
}

/// A terminal: what runs in it and, where there are several folders, which it
/// is of, with the cell that ends it. It owns its right edge.
fn tab(id: TerminalId) -> View {
    let Here { store, window } = here();
    let line = store.select(move |model| terminals::line(model, id));
    let shown = store.select(move |model| terminals::shown(model, window) == Some(id));
    let pick = pressable!(button(), background)
        .focusable(false)
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .pl(px(CELL_PADDING))
        .flex_row()
        .items_center()
        .gap(px(MARK_GAP))
        .overflow_hidden()
        .accessibility_label("Show terminal")
        .tooltip(hint(move || line.with(says)))
        .on_press(move || {
            store.dispatch(Message::Terminals(TerminalMessage::Picked(window, id)));
        })
        .child(mark(move || line.with(|line| line.mark)))
        .child(
            text(move || line.with(says))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if shown.get() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        );
    view()
        .w(px(CELL_WIDTH))
        .min_w(px(LEAST_CELL))
        .flex_shrink(1.0)
        .h_full()
        .flex_row()
        .bg(move || {
            if shown.get() {
                theme().background
            } else {
                theme().card
            }
        })
        .border_r_1()
        .border_color(move || theme().border)
        .child(pick)
        .child(end(id, line))
}

fn says(line: &Line) -> SharedString {
    match line.folder.as_str() {
        "" => line.name.clone(),
        folder => format!("{} \u{b7} {folder}", line.name).into(),
    }
}

/// As wide for each, so that names line up.
fn mark(mark: impl Fn() -> Mark + 'static) -> View {
    view()
        .w(px(MARK_SIZE))
        .h(px(MARK_SIZE))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(square().bg(move || match mark() {
            Mark::Rest => tokens::text_faint(),
            Mark::Runs => theme().primary,
            Mark::Failed => theme().destructive,
        }))
}

/// Ends the terminal. Where something runs in it, the first press only asks:
/// the second one means it, and a pointer that leaves does not.
fn end(id: TerminalId, line: Memo<Line>) -> View {
    let Here { store, .. } = here();
    let send = move |message| store.dispatch(Message::Terminals(message));
    let asks = computed(move || line.with(|line| line.asked));
    let cell = pressable!(button(), background)
        .group()
        .focusable(false)
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .accessibility_label("End terminal")
        .tooltip(hint(move || match line.with(|line| line.mark) {
            Mark::Runs => format!("End {}", line.with(|line| line.name.clone())),
            _ => "End the terminal".to_owned(),
        }))
        .on_press(move || send(TerminalMessage::Ends(id)))
        .child(dynamic(move || {
            if asks.get() {
                text("End?")
                    .text_size(px(TEXT_SIZE))
                    .text_color(move || theme().destructive)
                    .into_element()
            } else {
                glyph(Icon::Close, END_ICON_SIZE, Tone::Danger).into_element()
            }
        }));
    view()
        .h_full()
        .flex_shrink_0()
        .w(move || px(if asks.get() { ASKS_WIDTH } else { END_WIDTH }))
        .on_mouse_leave(move |_: &MouseEvent| {
            if asks.get_untracked() {
                send(TerminalMessage::Kept);
            }
        })
        .child(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_large_enough_and_stays_in_any_window() {
        let across = |room| fit(room, SHARE.0, LEAST.0);
        assert_eq!((across(2000.0), down(1500.0)), (1400.0, (285.0, 930.0)));
        // Half a screen, and the smallest window there is.
        assert_eq!((across(700.0), down(900.0)), (684.0, (171.0, 558.0)));
        assert_eq!((across(560.0), down(360.0)), (544.0, (8.0, 296.0)));
        // A low one: it is as tall as it is to be, but higher.
        assert_eq!(down(500.0), (24.0, 420.0));
        assert_eq!((across(0.0), down(0.0)), (0.0, (0.0, 0.0)));
    }
}
