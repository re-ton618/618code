//! The message box of a phone: the field over the whole width, and under it a
//! row of cells, the one that sends at its end. Enter is a new line. Its strips
//! and its field are the desktop's ([`crate::shell::chat::composer`]).
//!
//! ```text
//! │ Message Opus…                         │  42 and more
//! │ Opus   │ ? │ ⌇ │                  │ ↑ │  48
//! │ Medium │   │   │                  │   │
//! ```

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::menu::{self, row};
use super::{BAR_TEXT_MOST, PADDING, setup};
use crate::model::commands::Choice;
use crate::model::computer::{self, Message as ComputerMessage};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId, select, steering};
use crate::shell::chat::composer::field::{PADDING_Y, field, line_height};
use crate::shell::chat::composer::hints::hints;
use crate::shell::chat::composer::{Sends, notices};
use crate::shell::chat::menus::icon;
use crate::shell::parts::dismiss;
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_cell, glyph, pressable, warning_strip};

/// A cell under the field, and the widest that of the model gets.
const CELL: f32 = 48.0;
const MOST_MODEL: f32 = 150.0;
const SEND_WIDTH: f32 = 64.0;
const ICON_SIZE: f32 = 18.0;
const STOP_SIZE: f32 = 16.0;
const MODEL_SIZE: f32 = 13.0;
const EFFORT_SIZE: f32 = 12.0;

pub(super) fn composer(thread: ThreadId) -> View {
    let border = move || theme().border;
    let Here { store, .. } = here();
    let sheet = menu::sheet();
    // The commands open them too, and what they are of by itself.
    let Composer {
        setup: runs_with,
        commanded,
        permissions,
        ..
    } = store.composer(thread);
    effect(move || {
        if runs_with.is_open() {
            runs_with.close();
            untracked(|| match commanded.replace(None) {
                Some(Choice::Model) => sheet.open("Model", move || setup::models(thread)),
                Some(Choice::Effort) => sheet.open("Effort", move || setup::efforts(thread)),
                None => sheet.open("What it runs with", move || setup::of_begun(thread)),
            });
        }
    });
    effect(move || {
        if permissions.get() {
            permissions.set(false);
            untracked(|| sheet.open("Permission", move || setup::permissions(thread)));
        }
    });
    // How tall the field's text is.
    let typed = signal(line_height());
    // Why something that was picked does not go along.
    let left_out = signal(None::<SharedString>);
    view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(border)
        .children(hints(thread, signal(0.0)))
        .child(refused(thread))
        .children(notices(thread))
        .child(dynamic(move || {
            let why = left_out.get()?;
            Some(warning_strip(why).border_b_1().border_color(border))
        }))
        .child(
            view()
                .w_full()
                .h(move || px(typed.get() + 2.0 * PADDING_Y))
                .flex_row()
                .child(field(thread, typed, signal(0.0))),
        )
        .child(
            view()
                .w_full()
                .h(px(CELL + CHROME_BORDER_WIDTH))
                .flex_row()
                .border_t_1()
                .border_color(border)
                .child(model_cell(thread))
                .child(permission_cell(thread))
                .child(attach_cell(thread, left_out))
                .child(view().flex_1())
                .child(send_cell(thread)),
        )
}

/// Why the last thing the user did in the thread was not done on the computer,
/// until they read it. A message that was refused is in the field again.
fn refused(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let refused = store.select(move |model| computer::refused(model, thread));
    let border = move || theme().border;
    let read = move || store.dispatch(Message::Computer(ComputerMessage::RefusalRead(thread)));
    dynamic(move || {
        let why = refused.get()?;
        Some(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .bg(tokens::warning_tint)
                .border_b_1()
                .border_color(border)
                .child(
                    warning_strip(why)
                        .flex_1()
                        .min_w(px(0.0))
                        .bg(|| AdaptiveColor::TRANSPARENT),
                )
                .child(dismiss(read)),
        )
    })
}

/// A cell of the row, with its right edge.
fn cell(on_press: impl Fn() + 'static) -> ButtonElement {
    let cell = button()
        .group()
        .h_full()
        .min_w(px(CELL))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_r_1()
        .border_color(move || theme().border);
    pressable!(cell, background).on_press(on_press)
}

/// The model over its effort. All that the thread runs with is chosen there.
fn model_cell(thread: ThreadId) -> ButtonElement {
    let Here { store, .. } = here();
    let runs = store.select(move |model| select::runs_on(model, thread));
    let part = move |read: fn(&(SharedString, SharedString)) -> &SharedString| {
        text(move || runs.with(|runs| read(runs).clone()))
    };
    let line = |says: Text, size: f32| {
        says.text_size(px(size))
            .max_font_size_multiplier(BAR_TEXT_MOST)
            .number_of_lines(1)
    };
    cell(move || store.composer(thread).setup.open())
        .accessibility_label("Model")
        .max_w(px(MOST_MODEL))
        .items_start()
        .px(px(PADDING))
        .child(
            line(part(|(name, _)| name), MODEL_SIZE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            line(part(|(_, effort)| effort), EFFORT_SIZE)
                .text_color(move || theme().muted_foreground),
        )
}

fn permission_cell(thread: ThreadId) -> ButtonElement {
    let Here { store, .. } = here();
    let holds = store.select(move |model| select::permission(model, thread));
    let label = move || SharedString::from(format!("Permission: {}", holds.get().label()));
    cell(move || store.composer(thread).permissions.set(true))
        .accessibility_label(label)
        .child(dynamic(move || {
            glyph(icon(holds.get()), ICON_SIZE, Tone::Quiet)
        }))
}

fn attach_cell(thread: ThreadId, left_out: Signal<Option<SharedString>>) -> ButtonElement {
    let Here { store, .. } = here();
    let sheet = menu::sheet();
    let tell = move |why| left_out.set(Some(why));
    let rows = move || {
        view()
            .child(row("Pictures", move || {
                left_out.set(None);
                store.attach_pictures(thread, tell);
            }))
            .child(row("Files", move || {
                left_out.set(None);
                store.attach_files(thread, tell);
            }))
    };
    cell(move || sheet.open("Attach", rows))
        .accessibility_label("Attach")
        .child(glyph(Icon::Attach, ICON_SIZE, Tone::Quiet))
}

/// It is told from the others without being pointed at.
fn stop_glyph() -> Svg {
    let icon = Icon::Stop.view(STOP_SIZE);
    icon.text_color(move || theme().destructive)
}

/// Sends what is typed or, while nothing is, stops the turn that runs. Held, it
/// sends the other way than Settings has it, where a turn runs.
fn send_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let sends = store.select(move |model| Sends::of(model, thread));
    let send = move |message| {
        store.dispatch(Message::Threads(message));
        // What comes of it is to be seen.
        dismiss_keyboard();
    };
    dynamic(move || {
        let sends = sends.get();
        let (icon, label, tone) = sends.looks();
        let cell = chrome_cell(label)
            .w(px(SEND_WIDTH))
            .border_l_1()
            .border_color(move || theme().border)
            .on_press(move || send(sends.message(thread)))
            .when(tone == Tone::Accent, |cell| cell.bg(tokens::chosen_tint))
            .child(match sends {
                Sends::Stop => stop_glyph().into_element(),
                _ => glyph(icon, ICON_SIZE, tone).into_element(),
            });
        let has_two = matches!(sends, Sends::While(_))
            && store.peek(|model| steering::ways(model, thread).len() > 1);
        if has_two {
            cell.on_long_press(move || send(ThreadMessage::SentOther(thread)))
        } else {
            cell
        }
    })
}
