//! The cell of the usage limits, in the warning's color once one is nearly
//! used up, and its popup: how much of each provider's limits is, and when
//! they start over.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::agent::{Usage, UsageWindow};
use crate::format;
use crate::model::chrome::{self, NEARLY_USED};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Popup, bar_popup, chrome_cell, hint, progress, section_title, strip};

const POPUP_WIDTH: f32 = 320.0;
/// A limit: its line of text over its line of progress.
const ROW_HEIGHT: f32 = 44.0;
const PADDING: f32 = 10.0;
const GAP: f32 = 6.0;
const TEXT_SIZE: f32 = 11.0;
/// The share's column: "100%" stands still as it counts.
const SHARE_WIDTH: f32 = 32.0;

pub(super) fn usage_cell() -> impl IntoElement {
    let Here { store, .. } = here();
    let tight = store.select(chrome::tightest_limit);
    let color = move |quiet: fn() -> AdaptiveColor| {
        move || {
            if tight.with(Option::is_some) {
                tokens::warning()
            } else {
                quiet()
            }
        }
    };
    let popup = Popup::new();
    let trigger = chrome_cell("Usage limits")
        .w(px(BAR_CELL_WIDTH))
        .border_l_1()
        .border_color(move || theme().border)
        .style_when(
            move || popup.is_open(),
            |s| s.bg(move || theme().background),
        )
        .tooltip(hint(move || match tight.get() {
            Some((provider, window, used)) => SharedString::from(format!(
                "{provider} \u{b7} {window}: {} used",
                percent(used)
            )),
            None => "Usage limits".into(),
        }))
        .child(
            Icon::Gauge
                .view(BAR_ICON_SIZE)
                .text_color(color(|| theme().muted_foreground))
                .group_hover(move |s| s.text_color(color(|| theme().foreground))),
        );
    bar_popup(popup, POPUP_WIDTH, trigger, || limits().into_element())
}

fn percent(used: f32) -> String {
    format!("{}%", (used * 100.0).round())
}

fn limits() -> impl IntoElement {
    let Here { store, .. } = here();
    let count = store.select(|model| model.offers.usage.len());
    let none = computed(move || count.get() == 0);
    view()
        .w_full()
        .child(when(none, || {
            strip("None of your providers tells of a limit.")
        }))
        .child(dynamic(move || {
            (0..count.get())
                .map(|at| {
                    let usage = store.select(move |model| model.offers.usage.get(at).cloned());
                    untracked(|| provider(usage))
                })
                .collect::<Vec<_>>()
        }))
}

/// A provider's limits under its name.
fn provider(usage: Memo<Option<Usage>>) -> View {
    let (name, windows) = usage.with(|usage| {
        let usage = usage.as_ref();
        usage.map_or_else(Default::default, |usage| {
            (usage.provider.clone(), usage.windows.len())
        })
    });
    view()
        .w_full()
        .child(section_title(name))
        .children((0..windows).map(|at| {
            limit(computed(move || {
                usage.with(|usage| usage.as_ref()?.windows.get(at).cloned())
            }))
        }))
}

/// A limit: how long it lasts, when it starts over, and how much is used.
fn limit(window: Memo<Option<UsageWindow>>) -> View {
    let clock = here().store.clock();
    let used =
        computed(move || window.with(|window| window.as_ref().map_or(0.0, |window| window.used)));
    let nearly = computed(move || used.get() >= NEARLY_USED);
    let line = |says: Text| says.text_size(px(TEXT_SIZE)).number_of_lines(1);
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .justify_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .child(
                    line(text(move || {
                        window.with(|window| {
                            window
                                .as_ref()
                                .map(|window| window.label.clone())
                                .unwrap_or_default()
                        })
                    }))
                    .flex_1()
                    .min_w(px(0.0))
                    .text_color(move || theme().popover_foreground),
                )
                .child(
                    line(text(move || {
                        window.with(|window| {
                            let resets_at = window.as_ref().and_then(|window| window.resets_at);
                            resets_at.map_or_else(SharedString::default, |at| {
                                let until = format::until(at - clock.get());
                                format!("Resets {until}").into()
                            })
                        })
                    }))
                    .flex_shrink_0()
                    .tabular_nums()
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    line(text(move || SharedString::from(percent(used.get()))))
                        .w(px(SHARE_WIDTH + PADDING))
                        .flex_shrink_0()
                        .text_right()
                        .tabular_nums()
                        .text_color(move || {
                            if nearly.get() {
                                tokens::warning()
                            } else {
                                theme().popover_foreground
                            }
                        }),
                ),
        )
        .child(progress(used, nearly))
}
