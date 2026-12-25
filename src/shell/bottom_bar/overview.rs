//! The leftmost cell: how many threads run and wait, in the warning's tint
//! while any waits. Pressed, the list of them, those that wait first with
//! their answers, each to be opened or stopped.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::Side;
use crate::model::chrome::{self, Asks, Group};
use crate::model::select::{self, Counts};
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Status, ThreadId};
use crate::shell::agents::answers;
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, quiet_color, square, status_mark};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{
    self, Icon, Popup, Tone, bar_popup, chrome_button, chrome_cell, hint, pressable, section_title,
    strip,
};

/// The cell, its edge included.
pub(super) const WIDTH: f32 = 84.0;
const PADDING: f32 = 9.0;
/// Between the square before a count and the count.
const SQUARE_GAP: f32 = 6.0;
const TEXT_SIZE: f32 = 11.0;
const LINE_HEIGHT: f32 = 14.0;
const POPUP_WIDTH: f32 = 400.0;
/// What the list may take of a tall window; it scrolls past that, and where
/// the popup has less room.
const MAX_HEIGHT: f32 = 480.0;
const ROW_HEIGHT: f32 = 45.0;
const ROW_PADDING: f32 = 10.0;
const TITLE_SIZE: f32 = 12.0;
const LINE_SIZE: f32 = 11.0;
const LAST_ROW_HEIGHT: f32 = 36.0;

pub(super) fn overview(side: Side) -> impl IntoElement {
    let Here { store, .. } = here();
    let counts = store.select(select::counts);
    let waits = computed(move || counts.get().waiting > 0);
    let popup = Popup::new();
    // A count of nothing is quiet.
    let line = move |of: fn(Counts) -> usize,
                     what: &'static str,
                     mark: fn() -> AdaptiveColor,
                     says: fn() -> AdaptiveColor| {
        let count = computed(move || of(counts.get()));
        let color = move |some: fn() -> AdaptiveColor, none: fn() -> AdaptiveColor| {
            move || if count.get() > 0 { some() } else { none() }
        };
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(SQUARE_GAP))
            .child(square().bg(color(mark, tokens::text_faint)))
            .child(
                text(move || SharedString::from(format!("{} {what}", count.get())))
                    .text_size(px(TEXT_SIZE))
                    .line_height(px(LINE_HEIGHT))
                    .number_of_lines(1)
                    .tabular_nums()
                    .text_color(color(says, || theme().muted_foreground)),
            )
    };
    let trigger = side
        .edge(chrome_cell("Active threads"))
        .w(px(WIDTH))
        .flex_col()
        .items_start()
        .px(px(PADDING))
        .style_when(waits, |s| s.bg(tokens::loud_warning_tint))
        .child(line(
            |counts| counts.running,
            "running",
            || theme().primary,
            || theme().foreground,
        ))
        .child(line(
            |counts| counts.waiting,
            "waiting",
            tokens::warning,
            tokens::warning,
        ));
    bar_popup(popup, POPUP_WIDTH, trigger, move || {
        list(popup).into_element()
    })
}

fn list(popup: Popup) -> impl IntoElement {
    let here = here();
    let group = move |of: Group| {
        let threads = here.store.select(move |model| chrome::group(model, of));
        let some = computed(move || threads.with(|threads| !threads.is_empty()));
        view()
            .w_full()
            .child(when(some, move || section_title(of.label())))
            .child(each(
                threads,
                |thread| *thread,
                move |thread, _| row(popup, thread.get_untracked()),
            ))
    };
    let none = here
        .store
        .select(|model| select::counts(model) == Counts::default());
    view()
        .w_full()
        .child(when(none, || {
            strip("No threads running or waiting.")
                .border_b_1()
                .border_color(move || theme().border)
        }))
        .child(
            scroll()
                .w_full()
                .max_h(move || px(MAX_HEIGHT.min(popup.room() - LAST_ROW_HEIGHT)))
                .child(group(Group::Waiting))
                .child(group(Group::Running)),
        )
        .child(
            ui::button("Show all agents", move || {
                popup.close();
                here.show(Kind::Agents);
            })
            .w_full()
            .h(px(LAST_ROW_HEIGHT)),
        )
}

/// A thread at work: what it is called over what it does or, where it
/// waits, asks, with the answers under it.
fn row(popup: Popup, id: ThreadId) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let title = move || line.with(|line| line.title.clone());
    let asks = store.select(move |model| chrome::asks(model, id));
    let doing = computed(move || match asks.get() {
        Some(Asks::Approval { reason, what, .. }) if reason.is_empty() => what,
        Some(Asks::Approval { reason, what, .. }) => {
            SharedString::from(format!("{what} \u{b7} {reason}"))
        }
        _ => line.with(|line| line.doing.clone()),
    });
    let status = move || -> Status { line.with(|line| line.status) };
    let waits = computed(move || status().awaits_user());
    let quiet = move || quiet_color(status());
    let time = store.time_of(id);
    let open = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .gap(px(ROW_PADDING))
        .px(px(ROW_PADDING));
    let open = pressable!(open, card)
        .accessibility_label(move || SharedString::from(format!("Open {}", title())))
        .tooltip(hint(move || doing.get()))
        .on_press(move || {
            popup.close();
            here.show(Kind::Thread(id));
        })
        .child(status_mark(status))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(title)
                        .text_size(px(TITLE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .text_color(move || theme().popover_foreground),
                )
                .child(
                    text(move || doing.get())
                        .text_size(px(LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(quiet),
                ),
        )
        .child(
            text(move || time.get())
                .flex_shrink_0()
                .text_size(px(LINE_SIZE))
                .number_of_lines(1)
                .tabular_nums()
                .text_color(quiet),
        );
    view()
        .w_full()
        .style_when(waits, |s| s.bg(tokens::warning_tint))
        .child(
            view()
                .w_full()
                .h(px(ROW_HEIGHT))
                .flex_row()
                .border_b_1()
                .border_color(move || theme().border)
                .child(open)
                .child(
                    chrome_button(Icon::Stop, BAR_ICON_SIZE, "Stop", Tone::Danger, move || {
                        here.dispatch(Message::Threads(ThreadMessage::Stopped(id)));
                    })
                    .w(px(BAR_CELL_WIDTH))
                    .border_l_1()
                    .border_color(move || theme().border),
                ),
        )
        .child(view().w_full().bg(move || theme().card).child(answers(id)))
}
