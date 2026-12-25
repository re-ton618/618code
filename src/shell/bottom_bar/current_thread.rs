//! The thread the bar speaks of: its title over its agent and status.
//! Pressed, the recent threads to switch to.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::Side;
use crate::model::aside;
use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::{Status, ThreadId};
use crate::shell::parts::{mark_column, quiet_color};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Popup, bar_popup, chrome_cell, hint, pressable, section_title};

const PADDING: f32 = 10.0;
const TITLE_SIZE: f32 = 12.0;
const LINE_SIZE: f32 = 11.0;
/// Under this it says the status alone, without the agent.
const AGENT_FROM: f32 = 130.0;
const POPUP_WIDTH: f32 = 340.0;
const ROW_HEIGHT: f32 = 40.0;
const ROW_TITLE_SIZE: f32 = 11.0;
const ROW_LINE_SIZE: f32 = 10.0;
/// The most threads it lists.
const MOST_RECENT: usize = 10;

/// The cell, `width` wide with its edge.
pub(super) fn current_thread(
    side: Side,
    current: Memo<Option<ThreadId>>,
    width: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let Here { store, .. } = here();
    let line = store.select(move |model| Some(select::line(model, current.get()?)));
    let title = computed(move || {
        line.with(|line| match line {
            Some(line) => line.title.clone(),
            None => "No thread".into(),
        })
    });
    let about = move |agent: bool| {
        line.with(|line| match line {
            Some(line) if agent => {
                SharedString::from(format!("{} \u{b7} {}", line.agent, line.state()))
            }
            Some(line) => line.state(),
            None => "Recent threads".into(),
        })
    };
    let place = store.select(move |model| {
        let (folder, branch) = select::works_in(model, current.get()?);
        Some(match branch.as_str() {
            "" => format!("\n{folder}"),
            _ => format!("\n{folder} \u{b7} {branch}"),
        })
    });
    let popup = Popup::new();
    let trigger = side
        .edge(chrome_cell("Switch thread"))
        .w(move || px(width()))
        .flex_col()
        .items_start()
        .px(px(PADDING))
        .style_when(
            move || popup.is_open(),
            |s| s.bg(move || theme().background),
        )
        .tooltip(hint(move || {
            let place = place.get().unwrap_or_default();
            SharedString::from(format!("{}\n{}{place}", title.get(), about(true)))
        }))
        .child(
            text(move || title.get())
                .w_full()
                .text_size(px(TITLE_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(move || {
                    if line.with(Option::is_some) {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .child(
            text(move || about(width() >= AGENT_FROM))
                .w_full()
                .text_size(px(LINE_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    let status = line.with(|line| line.as_ref().map(|line| line.status));
                    quiet_color(status.unwrap_or_default())
                }),
        );
    bar_popup(popup, POPUP_WIDTH, trigger, move || {
        recent(popup, current).into_element()
    })
}

/// The threads the user looked at, as they are when it opens.
fn recent(popup: Popup, current: Memo<Option<ThreadId>>) -> impl IntoElement {
    let Here { store, .. } = here();
    let threads: Vec<ThreadId> =
        store.peek(|model| aside::recent(model).take(MOST_RECENT).collect());
    view()
        .w_full()
        .child(section_title("Recent threads"))
        .children(threads.into_iter().map(|id| {
            let line = store.select(move |model| select::line(model, id));
            let under = move || {
                line.with(|line| {
                    let state = line.state();
                    format!("{} \u{b7} {} \u{b7} {state}", line.project, line.agent).into()
                })
            };
            row(popup, id, move || current.get() == Some(id), under)
        }))
}

/// A thread to be shown, over what `under` says of it.
pub(super) fn row(
    popup: Popup,
    id: ThreadId,
    chosen: impl Fn() -> bool + 'static,
    under: impl Fn() -> SharedString + 'static,
) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let title = store.select(move |model| select::tab_title(model, Kind::Thread(id)));
    let status = store.select(move |model| -> Status { select::status(model, id) });
    let time = store.time_of(id);
    let chosen = computed(chosen);
    let row = button()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(PADDING))
        .px(px(PADDING))
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    pressable!(row, card)
        .selected(chosen)
        .accessibility_label(move || title.get())
        .on_press(move || {
            popup.close();
            here.show(Kind::Thread(id));
        })
        .child(mark_column(move || status.get()))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(title)
                        .text_size(px(ROW_TITLE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || {
                            if chosen.get() {
                                theme().primary
                            } else {
                                theme().popover_foreground
                            }
                        }),
                )
                .child(
                    text(under)
                        .text_size(px(ROW_LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || quiet_color(status.get())),
                ),
        )
        .child(
            text(move || time.get())
                .flex_shrink_0()
                .text_size(px(ROW_LINE_SIZE))
                .tabular_nums()
                .text_color(move || theme().muted_foreground),
        )
}
