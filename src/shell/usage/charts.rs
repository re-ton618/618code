//! The charts of the Usage tab: a bar for each hour, day or more, and a
//! calendar with a square for each day.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate};
use nsh_base::theme;
use nsh_core::prelude::*;

use super::cost;
use crate::format;
use crate::ledger::{Bar, Report, Sum};
use crate::ui::{hint, section_title};

/// The bars, over their labels.
const HEIGHT: f32 = 120.0;
const PADDING_X: f32 = 12.0;
const PADDING_Y: f32 = 10.0;
const BAR_GAP: f32 = 2.0;
const BAR_MIN_HEIGHT: f32 = 2.0;
const LABELS_HEIGHT: f32 = 16.0;
const LABEL_SIZE: f32 = 9.0;
/// Fits "24 Dec". A bar may be less wide.
const LABEL_WIDTH: f32 = 36.0;
/// The most labels under the bars; the rest are left out.
const MOST_LABELS: usize = 8;
/// The bars that are not the highest.
const BAR_TINT: f32 = 0.45;

/// A square of the calendar, at least and at most, and the room between two.
const SMALLEST: f32 = 11.0;
const LARGEST: f32 = 16.0;
const SQUARE_GAP: f32 = 2.0;
/// The column of the names of the days, and the name of a month.
const NAMES_WIDTH: f32 = 28.0;
const MONTH_WIDTH: f32 = 30.0;
/// A year.
const MOST_WEEKS: usize = 53;
/// How strong the accent is on a day with nothing, and from the quarter of
/// the days that cost the least to that of those that cost the most.
const STRENGTHS: [f32; 5] = [0.0, 0.25, 0.45, 0.7, 1.0];

/// The highest bar is in the accent, the others in a tint of it. Each tells
/// its figures on hover.
pub(super) fn bars(bars: &[Bar]) -> View {
    let highest = bars.iter().map(|bar| bar.sum.cost).max().unwrap_or(0);
    let every = bars.len().div_ceil(MOST_LABELS).max(1);
    let columns = bars.iter().map(|bar| {
        let cost = bar.sum.cost;
        let share = cost as f32 / highest.max(1) as f32;
        let is_highest = highest > 0 && cost == highest;
        let said = told(&bar.detail, &bar.sum);
        view()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .justify_end()
            .tooltip(hint(said.clone()))
            .role(AccessibilityRole::Text)
            .label(said)
            .child(
                view()
                    .w_full()
                    .h(relative(share))
                    .min_h(px(if bar.sum.calls > 0 {
                        BAR_MIN_HEIGHT
                    } else {
                        0.0
                    }))
                    .bg(move || {
                        if is_highest {
                            theme().primary
                        } else {
                            theme().primary.opacity(BAR_TINT)
                        }
                    }),
            )
    });
    let labels = bars.iter().enumerate().map(|(index, bar)| {
        let shown = index % every == 0;
        let says = if shown { bar.label.clone() } else { "".into() };
        // Cut to its bar's width it would be of no use, so it takes none and
        // is over the bars beside it.
        view().flex_1().min_w(px(0.0)).items_center().child(
            view()
                .w(px(0.0))
                .items_center()
                .child(label(says).w(px(LABEL_WIDTH)).flex_shrink_0().text_center()),
        )
    });
    let row = || view().w_full().flex_row().gap(px(BAR_GAP));
    view()
        .w_full()
        .flex_shrink_0()
        .px(px(PADDING_X))
        .pt(px(PADDING_Y))
        .pb(px(PADDING_Y / 2.0))
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            row()
                .h(px(HEIGHT))
                .items_end()
                .border_b_1()
                .border_color(move || theme().border)
                .children(columns),
        )
        .child(row().h(px(LABELS_HEIGHT)).items_center().children(labels))
}

/// How many weeks the calendar has room for, and how large its squares are.
#[derive(Clone, Copy, PartialEq)]
struct Size {
    weeks: usize,
    square: f32,
}

impl Size {
    fn of(width: f32) -> Self {
        let room = width - NAMES_WIDTH + SQUARE_GAP;
        let all = (room / MOST_WEEKS as f32).floor() - SQUARE_GAP;
        let square = all.clamp(SMALLEST, LARGEST);
        let weeks = room / (square + SQUARE_GAP);
        Self {
            weeks: (weeks as usize).clamp(1, MOST_WEEKS),
            square,
        }
    }
}

/// Every day of the last weeks, as many as there is room for: a week a
/// column, from Monday on.
pub(super) fn calendar(report: &Report) -> View {
    let size = signal(Size::of(0.0));
    let days = report.calendar.clone();
    let today = report.today;
    let levels = Levels::of(&days);
    let border = move || theme().border;
    let names = ["Mon", "", "Wed", "", "Fri", "", ""].map(|name| {
        view()
            .h(move || px(size.get().square))
            .justify_center()
            .child(label(name.into()))
    });
    view()
        .w_full()
        .flex_shrink_0()
        .child(section_title("Activity"))
        .child(
            view()
                .w_full()
                .px(px(PADDING_X))
                .py(px(PADDING_Y))
                .border_b_1()
                .border_color(border)
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .overflow_hidden()
                        .on_layout(move |frame: &Bounds<Points>| {
                            let fits = Size::of(frame.size.width.0);
                            if size.get_untracked() != fits {
                                size.set(fits);
                            }
                        })
                        .child(
                            view()
                                .w(px(NAMES_WIDTH))
                                .flex_shrink_0()
                                .pt(px(LABELS_HEIGHT))
                                .gap(px(SQUARE_GAP))
                                .children(names),
                        )
                        .child(dynamic(move || {
                            let size = size.get();
                            untracked(|| columns(&days, &levels, today, size))
                        })),
                ),
        )
}

fn columns(
    days: &BTreeMap<NaiveDate, Sum>,
    levels: &Levels,
    today: NaiveDate,
    Size { weeks, square }: Size,
) -> View {
    let back = u64::from(today.weekday().num_days_from_monday()) + 7 * (weeks as u64 - 1);
    let first = today.checked_sub_days(Days::new(back)).unwrap_or(today);
    let columns = (0..weeks as u64).map(|week| {
        let day = |weekday| first.checked_add_days(Days::new(week * 7 + weekday));
        // A month is named over its first week, where it is not cut off.
        let named = (0..7).filter_map(day).find(|day| day.day() == 1);
        let named = named.filter(|_| week + 2 < weeks as u64);
        let month = named.map(|day| day.format("%b").to_string());
        let squares = (0..7).filter_map(day).map(|day| {
            let cell = view().w(px(square)).h(px(square)).flex_shrink_0();
            if day > today {
                return cell;
            }
            let sum = days.get(&day).copied().unwrap_or_default();
            let strength = STRENGTHS[levels.level(&sum)];
            let said = told(&day.format("%A, %-d %B %Y").to_string(), &sum);
            cell.tooltip(hint(said.clone()))
                .role(AccessibilityRole::Text)
                .label(said)
                .bg(move || {
                    if strength > 0.0 {
                        theme().primary.opacity(strength)
                    } else {
                        theme().border.opacity(0.5)
                    }
                })
        });
        view()
            .w(px(square))
            .flex_shrink_0()
            .gap(px(SQUARE_GAP))
            .child(
                view().w(px(0.0)).h(px(LABELS_HEIGHT - SQUARE_GAP)).child(
                    label(month.unwrap_or_default().into())
                        .w(px(MONTH_WIDTH))
                        .flex_shrink_0(),
                ),
            )
            .children(squares)
    });
    view()
        .flex_row()
        .gap(px(SQUARE_GAP))
        .children(columns.collect::<Vec<_>>())
}

/// What the days cost, in order: how strong a day is goes by its place
/// among them, or one dear day would leave the others all alike.
struct Levels(Vec<u64>);

impl Levels {
    fn of(days: &BTreeMap<NaiveDate, Sum>) -> Self {
        let mut costs: Vec<u64> = days.values().map(|day| day.cost).collect();
        costs.sort_unstable();
        Self(costs)
    }

    fn level(&self, day: &Sum) -> usize {
        if day.calls == 0 {
            return 0;
        }
        let place = self.0.partition_point(|&cost| cost <= day.cost);
        (place * 4).div_ceil(self.0.len())
    }
}

fn told(when: &str, sum: &Sum) -> SharedString {
    if sum.calls == 0 {
        return format!("{when}: nothing").into();
    }
    let tokens = format::count(sum.tokens.all());
    let calls = match sum.calls {
        1 => "1 call".to_owned(),
        calls => format!("{calls} calls"),
    };
    let cost = cost(sum).map_or("of unknown price".to_owned(), |cost| {
        format!("about {cost}")
    });
    format!("{when}: {cost}, {tokens} tokens in {calls}").into()
}

fn label(says: SharedString) -> Text {
    text(says)
        .text_size(px(LABEL_SIZE))
        .number_of_lines(1)
        .tabular_nums()
        .text_color(move || theme().muted_foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_as_strong_as_its_place_among_the_others() {
        let day = |cost| Sum {
            calls: 1,
            cost,
            ..Sum::default()
        };
        let days = |costs: &[u64]| {
            let first = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
            let days = first.iter_days().zip(costs.iter().map(|&cost| day(cost)));
            Levels::of(&days.collect())
        };
        let levels = days(&[1, 2, 3, 900]);
        let of = [1, 2, 3, 900].map(|cost| levels.level(&day(cost)));
        assert_eq!(of, [1, 2, 3, 4]);
        assert_eq!(levels.level(&Sum::default()), 0);
        assert_eq!(days(&[5]).level(&day(5)), 4);
    }
}
