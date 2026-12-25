//! The run button of the folder the window's current thread works in: it
//! starts the project's command, such as `cargo run`, in a terminal out of
//! sight, and pressed again ends all that runs in it. A square beside the
//! glyph tells how it goes, as at the terminals' cell. Where the user runs
//! something in that terminal since, it asks before it ends that. What else there is to
//! do is in the menu of the secondary button.
//!
//! Without a command it is a slim cell that asks for one, and only where the
//! bar has room to spare: the project's menu in the sidebar does it too.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::Message;
use crate::model::terminals::run::Button;
use crate::model::terminals::{Mark, Message as TerminalMessage};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, MORE_ICON_SIZE, MORE_WIDTH, square};
use crate::shell::run_command::{self, run_command};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{
    Icon, Popup, Tone, anchored_popup, bar_cell, bar_popup, chrome_glyph, glyph, hint, menu_row,
    pressable, subject_menu,
};

const MARK_GAP: f32 = 5.0;
const ASKS_SIZE: f32 = 11.0;

/// How wide the cell is, its right edge included, where there is a command
/// and where there is none.
pub(super) const fn width(command: bool) -> f32 {
    if command { BAR_CELL_WIDTH } else { MORE_WIDTH }
}

/// The cell, which `button` tells what to show. It is there only while there
/// is one.
pub(super) fn run(button: Memo<Option<Button>>) -> impl IntoElement {
    let has_command =
        computed(move || button.with(|of| of.as_ref().is_some_and(|of| of.says.is_some())));
    let project = computed(move || button.with(|of| of.as_ref().map(|of| of.project)));
    dynamic(move || {
        let (has_command, project) = (has_command.get(), project.get());
        // What hangs over it is of this project.
        project.map(|_| {
            untracked(|| {
                if has_command {
                    starts(button).into_element()
                } else {
                    asks(button).into_element()
                }
            })
        })
    })
}

fn edit(popup: Popup, button: Memo<Option<Button>>) -> AnyElement {
    let project = button.with_untracked(|of| of.as_ref().map(|of| of.project));
    let form = project.map(|project| run_command(popup, project));
    view().w_full().children(form).into_element()
}

/// Asks for a command.
fn asks(button: Memo<Option<Button>>) -> impl IntoElement {
    let popup = Popup::new();
    let trigger = chrome_glyph(
        Icon::Play,
        MORE_ICON_SIZE,
        "Give a command to run",
        Tone::Quiet,
    )
    .w(px(width(false)))
    .border_r_1()
    .border_color(move || theme().border)
    .style_when(
        move || popup.is_open(),
        |s| s.bg(move || theme().background),
    )
    .tooltip(hint("Give this folder a command to run"));
    bar_popup(popup, run_command::WIDTH, trigger, move || {
        edit(popup, button)
    })
}

/// Starts and ends it.
fn starts(button: Memo<Option<Button>>) -> impl IntoElement {
    let Here { store, window } = here();
    let popup = Popup::new();
    let anchor = element_ref();
    let mark = computed(move || button.with(|of| of.as_ref()?.mark));
    let runs = computed(move || button.with(|of| of.as_ref().is_some_and(|of| of.runs)));
    let loud = computed(move || button.with(|of| of.as_ref().is_some_and(|of| of.loud)));
    let asks = computed(move || button.with(|of| of.as_ref().is_some_and(|of| of.asks)));
    let send = move |message| store.dispatch(Message::Terminals(message));
    let cell = bar_cell!(nsh_base::button())
        .accessibility_label(move || SharedString::from(if runs.get() { "Stop it" } else { "Run" }))
        .on_press(move || {
            if let Some(project) = button.with_untracked(|of| of.as_ref().map(|of| of.project)) {
                send(TerminalMessage::RunPressed(project));
            }
        })
        .w(px(width(true)))
        .gap(px(MARK_GAP))
        .border_r_1()
        .border_color(move || theme().border)
        .style_when(loud, |s| s.bg(tokens::failed_tint))
        .tooltip(hint(move || {
            button.with(|of| {
                let says = of.as_ref().and_then(|of| of.says.clone());
                says.unwrap_or_default()
            })
        }))
        .child(dynamic(move || {
            if asks.get() {
                text("End?")
                    .text_size(px(ASKS_SIZE))
                    .text_color(move || theme().destructive)
                    .into_element()
            } else if runs.get() {
                glyph(Icon::Stop, MORE_ICON_SIZE, Tone::Quiet).into_element()
            } else {
                glyph(Icon::Play, BAR_ICON_SIZE, Tone::Quiet).into_element()
            }
        }))
        .child(when(
            move || mark.get().is_some() && !asks.get(),
            move || {
                square().bg(move || match mark.get() {
                    Some(Mark::Failed) => theme().destructive,
                    Some(Mark::Runs) => theme().primary,
                    Some(Mark::Rest) | None => tokens::text_faint(),
                })
            },
        ));
    let menu = subject_menu(cell, move |rows| {
        let terminal = button.with_untracked(|of| {
            let of = of.as_ref()?;
            Some((of.terminal?, of.waits))
        });
        let rows = match terminal {
            Some((id, _)) => rows.child(menu_row("Show its terminal", move || {
                send(TerminalMessage::Picked(window, id));
            })),
            None => rows,
        };
        let rows = match terminal {
            Some((id, true)) => rows.child(menu_row("Type the command now", move || {
                send(TerminalMessage::RunForced(id));
            })),
            _ => rows,
        };
        rows.child(menu_row("Change the command\u{2026}", move || popup.open()))
    });
    view()
        .element_ref(&anchor)
        .h_full()
        .flex_shrink_0()
        .on_mouse_leave(move |_: &MouseEvent| {
            if asks.get_untracked() {
                send(TerminalMessage::Kept);
            }
        })
        .child(menu)
        .child(anchored_popup(
            popup,
            run_command::WIDTH,
            Placement::Top,
            anchor,
            move || edit(popup, button),
        ))
}
