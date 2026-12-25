//! The cell of the usage limits: the tightest one that the current thread's
//! model counts against, in words where there is room for them, else as an
//! icon. A thread whose provider tells of no limit has the icon at any
//! width, which then speaks for all providers. Either is in the warning's
//! color once its limit is nearly used up. That it runs out before it starts
//! over, at the present pace, is in the words and the tooltip, and is no
//! warning yet. In the popup is how much of each provider's limits is, and
//! when they start over.

use nsh_base::theme;
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::Side;
use crate::agent::{Millis, UsageWindow};
use crate::format;
use crate::model::ThreadId;
use crate::model::chrome::{self, Limit, NEARLY_USED};
use crate::model::pace::Early;
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, INFO_WIDTH};
use crate::shell::{Here, here, phone};
use crate::theme as tokens;
use crate::ui::{Icon, Popup, bar_popup, chrome_cell, hint, progress, section_title, strip};

/// The cell in words, its edge included.
pub(super) const WIDTH: f32 = INFO_WIDTH;
/// Between whose limit it is and how much of it is used.
const SHARE_GAP: f32 = 4.0;
const LASTS_TEXT_SIZE: f32 = 10.0;
const POPUP_WIDTH: f32 = 320.0;
/// A limit: its line of text over its line of progress, and with a line more
/// where it runs out early.
const ROW_HEIGHT: f32 = 44.0;
const EARLY_ROW_HEIGHT: f32 = 64.0;
const PADDING: f32 = 10.0;
const GAP: f32 = 6.0;
const TEXT_SIZE: f32 = 11.0;
const LINE_HEIGHT: f32 = 1.35;
/// The share's column: "100%" stands still as it counts.
const SHARE_WIDTH: f32 = 32.0;
/// The same as a page on a phone.
const PHONE_ROW_HEIGHT: f32 = 62.0;
const PHONE_PADDING_Y: f32 = 12.0;
const PHONE_SHARE_WIDTH: f32 = 42.0;
const HOUR: Millis = 3_600_000;

/// The cell, in words while there is `room` for them and the thread has
/// a limit.
pub(super) fn usage_cell(
    side: Side,
    current: Memo<Option<ThreadId>>,
    room: Memo<bool>,
) -> impl IntoElement {
    let Here { store, .. } = here();
    let clock = store.clock();
    let own = store.select(move |model| chrome::limit_of(model, current.get()?, clock.get()));
    let all = store.select(move |model| chrome::tightest_limit(model, clock.get()));
    let limit = computed(move || own.get().or_else(|| all.get()));
    let spoken = computed(move || room.get() && own.with(Option::is_some));
    let popup = Popup::new();
    dynamic(move || {
        let spoken = spoken.get();
        untracked(|| {
            let trigger = side.edge(cell(spoken, limit)).style_when(
                move || popup.is_open(),
                |s| s.bg(move || theme().background),
            );
            bar_popup(popup, POPUP_WIDTH, trigger, || limits().into_element()).into_element()
        })
    })
}

fn cell(spoken: bool, limit: Memo<Option<Limit>>) -> View {
    let nearly = computed(move || {
        limit.with(|limit| {
            let limit = limit.as_ref();
            limit.is_some_and(|limit| limit.window.used >= NEARLY_USED)
        })
    });
    let color = move |quiet: fn() -> AdaptiveColor| {
        move || {
            if nearly.get() {
                tokens::warning()
            } else {
                quiet()
            }
        }
    };
    let cell = chrome_cell("Usage limits").tooltip(hint(move || match limit.get() {
        Some(Limit {
            provider,
            window,
            early,
        }) => {
            let used = percent(window.used);
            let mut says = format!("{provider} \u{b7} {}: {used} used", window.label);
            if let Some(early) = early {
                says = format!("{says}. {}", runs_out(early));
            }
            SharedString::from(says)
        }
        None => "Usage limits".into(),
    }));
    if !spoken {
        return cell.w(px(BAR_CELL_WIDTH)).child(
            Icon::Gauge
                .view(BAR_ICON_SIZE)
                .text_color(color(|| theme().muted_foreground))
                .group_hover(move |s| s.text_color(color(|| theme().foreground))),
        );
    }
    let clock = here().store.clock();
    let says = computed(move || limit.with(|limit| Some(words(limit.as_ref()?, clock.get()))));
    let part = move |read: fn(&[String; 3]) -> &String| {
        text(move || {
            says.with(|says| {
                let part = says.as_ref().map(|says| read(says).clone());
                SharedString::from(part.unwrap_or_default())
            })
        })
        .number_of_lines(1)
    };
    let over = move |says: Text| {
        says.text_size(px(TEXT_SIZE))
            .text_color(color(|| theme().foreground))
    };
    cell.flex_col()
        .items_stretch()
        .w(px(WIDTH))
        .px(px(PADDING))
        .child(
            // A long name is cut short, and not the share after it.
            view()
                .flex_row()
                .gap(px(SHARE_GAP))
                .child(
                    over(part(|[name, ..]| name))
                        .flex_shrink(1.0)
                        .min_w(px(0.0)),
                )
                .child(
                    over(part(|[_, share, _]| share))
                        .flex_shrink_0()
                        .tabular_nums(),
                ),
        )
        .child(
            part(|[.., under]| under)
                .text_size(px(LASTS_TEXT_SIZE))
                .text_color(move || theme().muted_foreground),
        )
}

/// Whose limit it is, how much of it is used, and how it goes on, in the few
/// words there is room for.
pub(in crate::shell) fn words(limit: &Limit, now: Millis) -> [String; 3] {
    let Limit {
        provider,
        window,
        early,
    } = limit;
    let name = window.models.first().unwrap_or(provider);
    let lasts = &window.lasts;
    let under = match (early, window.resets_at) {
        // There is no room for all of it, which the tooltip has.
        (Some(Early::By(..HOUR)), _) => "Runs out early".to_owned(),
        (Some(Early::By(early)), _) => format!("Runs out {} early", format::ago(*early)),
        (Some(Early::WithinTheHour), _) => "Runs out within 1h".to_owned(),
        (None, Some(at)) => format!("{lasts} \u{b7} {}", format::left(at - now)),
        (None, None) => lasts.to_string(),
    };
    [name.to_string(), percent(window.used), under]
}

fn runs_out(early: Early) -> String {
    match early {
        Early::By(early) => {
            let early = format::ahead(early);
            format!("At this pace it runs out about {early} before the reset.")
        }
        Early::WithinTheHour => "At this pace it runs out within the hour.".to_owned(),
    }
}

fn percent(used: f32) -> String {
    format!("{}%", (used * 100.0).round())
}

/// All limits of all providers, in the popup or as a page of a phone.
pub(in crate::shell) fn limits() -> View {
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
                .map(|at| untracked(|| provider(at)))
                .collect::<Vec<_>>()
        }))
}

/// The limits of the provider at `of` under its name.
fn provider(of: usize) -> View {
    let Here { store, .. } = here();
    let clock = store.clock();
    let (name, windows) = store.peek(|model| {
        let usage = model.offers.usage.get(of);
        usage.map_or_else(Default::default, |usage| {
            (usage.provider.clone(), usage.windows.len())
        })
    });
    view()
        .w_full()
        .child(section_title(name))
        .children((0..windows).map(|at| {
            let window =
                store.select(move |model| model.offers.usage.get(of)?.windows.get(at).cloned());
            let early =
                store.select(move |model| chrome::runs_out_early(model, (of, at), clock.get()));
            limit(window, early)
        }))
}

/// A limit: how long it lasts, when it starts over, how much is used and, where
/// it runs out before that, how `early`.
fn limit(window: Memo<Option<UsageWindow>>, early: Memo<Option<Early>>) -> View {
    let clock = here().store.clock();
    let used =
        computed(move || window.with(|window| window.as_ref().map_or(0.0, |window| window.used)));
    let nearly = computed(move || used.get() >= NEARLY_USED);
    let line = |says: Text| {
        says.text_size(px(phone::size(TEXT_SIZE, phone::SMALL_SIZE)))
            .line_height(LineHeight::Multiple(LINE_HEIGHT))
            .number_of_lines(1)
    };
    view()
        .w_full()
        .min_h(move || {
            px(if early.get().is_some() {
                phone::size(EARLY_ROW_HEIGHT, PHONE_ROW_HEIGHT)
            } else {
                phone::size(ROW_HEIGHT, PHONE_ROW_HEIGHT)
            })
        })
        .py(px(phone::size(0.0, PHONE_PADDING_Y)))
        .justify_center()
        .gap(px(GAP))
        .px(px(phone::size(PADDING, phone::PADDING)))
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
                        .min_w(px(phone::size(SHARE_WIDTH, PHONE_SHARE_WIDTH) + PADDING))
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
        .child(when(
            move || early.get().is_some(),
            move || {
                let says = move || early.get().map(runs_out).unwrap_or_default();
                line(text(move || SharedString::from(says())))
                    .tabular_nums()
                    .text_color(move || theme().popover_foreground)
            },
        ))
}
