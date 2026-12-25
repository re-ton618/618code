//! The Usage tab: what the agents on this computer used in a period, whether
//! this app ran them or not: tokens, what those would cost, and what for.
//!
//! ```text
//! ┌─────────┬─────────┬─────────┬──────────┐
//! │  Today  │ 7 days  │ 30 days │ All time │  37
//! ├─────────┴──┬──────┴─────┬───┴──────────┤
//! │ EST. COST  │ TOKENS     │ CALLS     …  │  figures
//! ├────────────┴────────────┴──────────────┤
//! │ COST A DAY                             │
//! │ ▂ ▅ █ ▃ …                              │  charts
//! │ ACTIVITY                               │
//! │ ▪ ▪ ▫ ▪ …                              │
//! │ MODELS                                 │
//! │ 1  Claude Opus 5.6     ▬▬▬▬    $142.77 │  lists
//! └────────────────────────────────────────┘
//! ```

mod charts;
mod lists;

use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Here, here};
use crate::format;
use crate::ledger::{Period, Report, Sum};
use crate::model::Message;
use crate::model::usage::{self, List, Message as UsageMessage};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{ROW_HEIGHT, caption, choice, section_title, strip, tag};

/// A figure: at least this wide, its value over a note.
const TILE_MIN_WIDTH: f32 = 150.0;
const TILE_PADDING_X: f32 = 12.0;
const TILE_PADDING_Y: f32 = 10.0;
const TILE_GAP: f32 = 3.0;
const TILE_VALUE_SIZE: f32 = 18.0;
const TILE_NOTE_SIZE: f32 = 10.0;

pub(super) fn usage() -> impl IntoElement {
    let Here { store, .. } = here();
    let report = store.select(usage::report);
    let border = move || theme().border;
    view()
        .flex_1()
        .min_h(px(0.0))
        .role(AccessibilityRole::List)
        .label("Usage")
        .child(periods())
        // The scroll outlives what is in it: new figures leave it where it
        // was.
        .child(scroll().flex_1().min_h(px(0.0)).child(dynamic(move || {
            match report.get() {
                None => strip("Reading what your agents used\u{2026}")
                    .border_b_1()
                    .border_color(border)
                    .into_element(),
                Some(report) if report.sum.calls == 0 => view()
                    .w_full()
                    .child(strip(nothing(&report)).border_b_1().border_color(border))
                    .children((!report.calendar.is_empty()).then(|| charts::calendar(&report)))
                    .into_element(),
                Some(report) => untracked(|| body(&report)).into_element(),
            }
        })))
}

/// A row of cells, one a period.
fn periods() -> View {
    let here = here();
    let chosen = here.store.select(|model| model.usage.period);
    let cells = Period::ALL.into_iter().enumerate().map(|(index, period)| {
        let cell = choice(
            period.label(),
            move || chosen.get() == period,
            move || here.dispatch(Message::Usage(UsageMessage::PeriodChosen(period))),
        );
        // The first has the edge of the pane.
        if index == 0 {
            cell.border_l(px(0.0))
        } else {
            cell
        }
    });
    view()
        .w_full()
        .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
        .children(cells)
}

fn nothing(report: &Report) -> SharedString {
    match report.period {
        Period::Day => "No agent was used today.".into(),
        Period::All => "No agent was used on this computer yet. OMP, Pi and Claude Code are \
                        looked for."
            .into(),
        period => format!("No agent was used in the last {}.", period.label()).into(),
    }
}

fn body(report: &Rc<Report>) -> View {
    let border = move || theme().border;
    view()
        .w_full()
        .child(figures(report))
        .child(section_title(match report.period {
            Period::Day => "Cost by the hour",
            _ => "Cost over time",
        }))
        .child(charts::bars(&report.bars))
        .child(charts::calendar(report))
        .child(lists::costs("Models", Some(List::Models), &report.models))
        .child(lists::costs(
            "Folders",
            Some(List::Projects),
            &report.projects,
        ))
        .child(lists::costs(
            "Threads",
            Some(List::Threads),
            &report.threads,
        ))
        .child(lists::costs("Kinds of work", None, &report.work))
        .child(lists::costs("Who used it", None, &report.parts))
        .child(lists::costs("Agents", None, &report.agents))
        .child(lists::tools(&report.tools))
        .child(
            strip(
                "Costs are estimates: what the tokens cost at the models' list prices, not what \
                 you pay for a subscription. They come from the agents where they tell them, and \
                 from their price lists where not. Which kind of work a turn was is told from the \
                 tools it used. All of it is read from the conversations that OMP, Pi and \
                 Claude Code keep on this computer, and stays here. What is in none of them, as \
                 Capri's answers, is not counted.",
            )
            .border_b_1()
            .border_color(border),
        )
}

/// How many of `count` figures are side by side where there is this much
/// room: all of them, or as many in each row.
fn beside(count: usize, width: f32) -> usize {
    let fit = (width / TILE_MIN_WIDTH) as usize;
    if fit >= count { count } else { fit.clamp(2, 3) }
}

/// The figures of the period, which wrap to the width.
fn figures(report: &Report) -> View {
    let Sum { calls, tokens, .. } = report.sum;
    let unknown = (report.sum.unpriced > 0).then(|| {
        format!(
            "and {} tokens of unknown price",
            format::count(report.sum.unpriced)
        )
    });
    let days = (report.days > 1).then(|| {
        (
            "Active days",
            format!("{} of {}", report.active, report.days),
            Some(format!(
                "{} in a row, {} at most",
                report.streak, report.longest
            )),
        )
    });
    let written = format!("{} written", format::count(tokens.output));
    let from_cache = tokens.cached * 100 / tokens.read().max(1);
    let speed = report.speed.a_second().map(|speed| {
        let first = report.speed.to_first();
        let first = first.map(|first| format!("{first} to the first"));
        ("Tokens a second", speed.to_string(), first)
    });
    let saved = saved(&report.sum).map(|saved| {
        (
            "Saved by the cache",
            saved,
            Some(format!("{from_cache}% read from it")),
        )
    });
    let cost = cost_or_unknown(&report.sum);
    let all = format::count(tokens.all()).to_string();
    let first = [
        ("Estimated cost", cost, unknown),
        ("Tokens", all, Some(written)),
        ("Model calls", grouped(calls.into()), None),
    ];
    let tiles: Vec<_> = first
        .into_iter()
        .chain(days)
        .chain(saved)
        .chain(speed)
        .collect();
    let count = tiles.len();
    let width = signal(0.0);
    let share = computed(move || 1.0 / beside(count, width.get()) as f32);
    view()
        .w_full()
        .flex_shrink_0()
        .flex_row()
        .flex_wrap()
        .border_b_1()
        .border_color(move || theme().border)
        .on_layout(move |frame: &Bounds<Points>| {
            if width.get_untracked() != frame.size.width.0 {
                width.set(frame.size.width.0);
            }
        })
        .children(
            tiles.into_iter().map(|(name, value, note)| {
                tile(name, value, note).w(move || relative(share.get()))
            }),
        )
}

/// One figure: its name, its value and what it says beside.
fn tile(name: &'static str, value: String, note: Option<String>) -> View {
    let note = note.unwrap_or_default();
    view()
        .min_w(px(0.0))
        .px(px(TILE_PADDING_X))
        .py(px(TILE_PADDING_Y))
        .gap(px(TILE_GAP))
        .role(AccessibilityRole::Text)
        .label(format!("{name}: {value}, {note}"))
        .child(tag(name.to_uppercase()))
        .child(
            caption(value, TILE_VALUE_SIZE)
                .tabular_nums()
                .text_color(move || theme().foreground),
        )
        .child(
            text(note)
                .text_size(px(TILE_NOTE_SIZE))
                .number_of_lines(1)
                .text_color(tokens::text_faint),
        )
}

/// In billionths of a dollar. A sum of no more than that, with a part that is
/// not known, tells nothing.
const CENT: u64 = 10_000_000;

/// What it cost, with a plus where nobody tells of a part of it; none where
/// that is all of it, or nearly.
fn cost(sum: &Sum) -> Option<String> {
    match (sum.cost, sum.unpriced) {
        (0, 0) => Some("$0".to_owned()),
        (cost, 0) => Some(dollars(cost)),
        (..CENT, _) => None,
        (cost, _) => Some(format!("{}+", dollars(cost))),
    }
}

fn cost_or_unknown(sum: &Sum) -> String {
    cost(sum).unwrap_or_else(|| "Unknown".to_owned())
}

/// What the cache saved, with a plus where that is not known of a part of
/// it, and unknown where that is all of it, or nearly. None where nothing was
/// read, or keeping it cost more than it saved.
fn saved(sum: &Sum) -> Option<String> {
    let is_part = sum.unlisted > 0;
    if is_part && sum.uncached.abs_diff(sum.read) <= CENT {
        return Some("Unknown".to_owned());
    }
    let saved = sum.uncached.checked_sub(sum.read)?;
    let more = if is_part { "+" } else { "" };
    (sum.uncached > 0).then(|| format!("{}{more}", dollars(saved)))
}

/// Billionths of a dollar, to the cent where there are few dollars.
fn dollars(billionths: u64) -> String {
    let dollars = billionths as f64 / 1e9;
    if dollars < 1_000.0 {
        format::dollars(dollars).to_string()
    } else {
        format!("${}", grouped(dollars.round() as u64))
    }
}

/// "12,493".
pub(super) fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut said = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_read_as_people_write_them() {
        assert_eq!(dollars(84_000_000), "$0.08");
        assert_eq!(dollars(1_408_953_118_555), "$1,409");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(
            [600.0, 680.0, 300.0].map(|width| beside(6, width)),
            [3, 3, 2]
        );
        assert_eq!([900.0, 1_140.0].map(|width| beside(6, width)), [6, 6]);
        // What nobody tells the price of is not free.
        let unknown = Sum {
            unpriced: 9,
            ..Sum::default()
        };
        assert_eq!(cost(&unknown), None);
        let partly = Sum {
            cost: 2_500_000_000,
            ..unknown
        };
        assert_eq!(cost(&partly).as_deref(), Some("$2.50+"));
        assert_eq!(cost(&Sum::default()).as_deref(), Some("$0"));
    }

    #[test]
    fn what_the_cache_saved_is_told_as_far_as_it_is_known() {
        let of = |read, uncached, unlisted| {
            saved(&Sum {
                read,
                uncached,
                unlisted,
                ..Sum::default()
            })
        };
        assert_eq!(of(0, 0, 0), None);
        assert_eq!(of(0, 0, 9).as_deref(), Some("Unknown"));
        // As good as nothing is known.
        let hardly = of(1_000_000, 4_000_000, 90_000);
        assert_eq!(hardly.as_deref(), Some("Unknown"));
        assert_eq!(of(1_000_000, 4_000_000, 0).as_deref(), Some("<$0.01"));
        assert_eq!(
            of(1_000_000_000, 3_500_000_000, 0).as_deref(),
            Some("$2.50")
        );
        assert_eq!(
            of(1_000_000_000, 3_500_000_000, 9).as_deref(),
            Some("$2.50+")
        );
        assert_eq!(of(2, 1, 0), None);
    }
}
