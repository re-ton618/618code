//! What a thread may cost, as a row of a page: an amount to be told at, and
//! one to stop at. Either is none where nothing is written.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use crate::agent::{Agent, Limits};
use crate::format;
use crate::theme as tokens;
use crate::ui::{label_column_row, selection, strip};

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
    row.child(amount("Warn at", limits.warn, move |warn| {
        set(&|limits| limits.warn = warn);
    }))
    .child(amount("Stop at", limits.stop, move |stop| {
        set(&|limits| limits.stop = stop);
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
                .on_blur(move || typed.set(written(kept.get())))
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
/// amount one can reach.
#[allow(clippy::option_option)]
fn read(text: &str) -> Option<Option<f64>> {
    let text = text.trim().trim_start_matches('$').trim_start();
    if text.is_empty() {
        return Some(None);
    }
    let amount: f64 = text.replace(',', ".").parse().ok()?;
    (amount.is_finite() && amount > 0.0).then_some(Some(amount))
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn an_amount_is_read_as_people_write_it_and_nothing_else_is_one() {
        assert_eq!(read(" $2,50"), Some(Some(2.5)));
        assert_eq!(read("$"), Some(None));
        for none in ["0", "-1", "five", "inf", "nan", "1.2.3"] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}
