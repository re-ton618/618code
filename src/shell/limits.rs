//! What a thread may cost, as a row of a page: an amount to be told at, and
//! one to stop at. Either is none where nothing is written.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use crate::agent::{Agent, Limits};
use crate::format;
use crate::model::spending::{LEAST, MOST};
use crate::theme as tokens;
use crate::ui::{Typing, label_column_row, selection, strip, warning_strip};

const TEXT_SIZE: f32 = 11.0;
const CELL_PADDING: f32 = 10.0;
/// The longest an amount gets.
const LENGTH: u32 = 9;

/// The row for a thread of `agent` with `limits`, which `set` is told as they
/// are typed; or why there are none.
pub(super) fn limits_row(
    agent: Agent,
    limits: Limits,
    set: impl Fn(&dyn Fn(&mut Limits)) + Copy + 'static,
) -> View {
    let row = label_column_row("Spending");
    if let Some(why) = agent.why_no_limit() {
        let why = strip(why).flex_1().justify_center();
        return row.child(cell().child(why));
    }
    let now = signal(limits);
    let change = move |change: &dyn Fn(&mut Limits)| {
        now.update(|limits| change(limits));
        set(change);
    };
    let row = row
        .child(amount("Warn at", limits.warn, move |warn| {
            change(&|limits| limits.warn = warn);
        }))
        .child(amount("Stop at", limits.stop, move |stop| {
            change(&|limits| limits.stop = stop);
        }));
    // One that nothing comes of is not to look as if it did.
    let in_vain = move || {
        let Limits { warn, stop } = now.get();
        warn.zip(stop).is_some_and(|(warn, stop)| warn >= stop)
    };
    view().w_full().child(row).child(when(in_vain, || {
        warning_strip("The thread stops before it cost enough for the warning.")
            .border_b_1()
            .border_color(move || theme().border)
    }))
}

fn cell() -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .border_l_1()
        .border_color(move || theme().border)
}

/// An amount of dollars. What is none that can be meant changes nothing, and
/// the last one that was shows again as the field is left.
fn amount(name: &'static str, of: Option<f64>, set: impl Fn(Option<f64>) + 'static) -> View {
    let written = |of: Option<f64>| of.map_or_else(String::new, format::amount);
    let typed = signal(written(of));
    let kept = stored(of);
    let reach = element_ref();
    let typing = Typing::of(reach, typed);
    cell()
        .px(px(CELL_PADDING))
        .focus_within(|s| s.bg(move || theme().card))
        .child(
            text(name)
                .flex_shrink_0()
                .pr(px(CELL_PADDING))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
        .child(
            input()
                .element_ref(&reach)
                .on_selection_change(move |to: &Selection| typing.selects(to))
                .on_focus(move || typing.begins())
                .label(format!("{name}, in dollars"))
                .value(typed)
                .max_length(LENGTH)
                .select_text_on_focus(true)
                .on_change(move |text: &str| {
                    typed.set(text.to_owned());
                    if let Some(amount) = read(text) {
                        kept.replace(amount);
                        set(amount);
                    }
                })
                .on_blur(move || {
                    typing.ends();
                    typed.set(written(kept.get()));
                })
                .placeholder("Never")
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().card))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
}

/// The amount in `text`: none for nothing; and none at all where it is no
/// amount, or none that a limit can be. A comma before three figures is one of
/// thousands to some and of a part to others: it is not guessed.
#[allow(clippy::option_option)]
fn read(text: &str) -> Option<Option<f64>> {
    let text = text.trim().trim_start_matches('$').trim_start();
    if text.is_empty() {
        return Some(None);
    }
    let of_amount = |letter: char| letter.is_ascii_digit() || letter == '.' || letter == ',';
    let unclear = text
        .split_once(',')
        .is_some_and(|(_, after)| after.len() == 3);
    if unclear || !text.chars().all(of_amount) {
        return None;
    }
    let amount: f64 = text.replace(',', ".").parse().ok()?;
    (LEAST..=MOST).contains(&amount).then_some(Some(amount))
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn an_amount_is_read_as_people_write_it_and_nothing_else_is_one() {
        assert_eq!(read(" $2,50"), Some(Some(2.5)));
        assert_eq!(read("$"), Some(None));
        assert_eq!(read("1000000"), Some(Some(1_000_000.0)));
        for none in [
            "0", "-1", "five", "inf", "nan", "1.2.3", "1,000", "1,000.50", "1e3", "0.00001",
            "1000001",
        ] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}
