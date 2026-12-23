//! The composer of a thread that works, in one line: what the agent does
//! now, what it was told or is about to be, how far it is, and a light that
//! runs along the top. Pointed at or pressed, it gives way to the whole
//! composer ([`super::composer`]).

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::row::MARK_COLUMN;
use crate::model::{Status, ThreadId, select};
use crate::shell::parts::{BAR_CELL_WIDTH, doing_color, status_mark};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, hint, pressable};

/// The line, with the edge over it.
pub(super) const HEIGHT: f32 = 32.0 + CHROME_BORDER_WIDTH;
const TEXT_SIZE: f32 = 11.0;
const COUNT_SIZE: f32 = 10.0;
const GAP: f32 = 12.0;
const ICON_GAP: f32 = 6.0;
const ICON_SIZE: f32 = 11.0;
/// "1m 04s" stands still as it counts.
const TIME_WIDTH: f32 = 40.0;
/// From these widths on there is room for how far it is, and for what was
/// said: what it does comes first.
const COUNTS_FROM: f32 = 340.0;
const SAID_FROM: f32 = 460.0;
/// The most of the line that what it does takes beside what was said.
const DOING_SHARE: f32 = 0.45;
/// The light: its height, the part of the line it is long, and how long it
/// takes from one end to the other. It needs no more frames than that.
const LIGHT_HEIGHT: f32 = 2.0;
const LIGHT_SHARE: f32 = 0.22;
const LIGHT_MS: f32 = 1_800.0;
const LIGHT_RATE: f32 = 60.0;

/// The line over the bottom of a composer `width` wide. The cell that sends
/// or stops is drawn over its end.
pub(super) fn compact(thread: ThreadId, width: ReadSignal<f32>) -> impl IntoElement {
    let Here { store, .. } = here();
    let status = store.select(move |model| select::status(model, thread));
    let doing = store.select(move |model| select::line(model, thread).doing);
    let began = store.select(move |model| model.threads.get(&thread)?.turn_began);
    let elapsed = store.elapsed(move || began.get());
    let runs = computed(move || status.get() == Status::Running);
    // What is typed comes before what was said: it is still to be sent.
    let words = store.select(move |model| {
        let draft = select::draft(model, thread);
        let typed = !draft.trim().is_empty();
        let says = if typed {
            draft.into()
        } else {
            select::last_said(model, thread)
        };
        (typed, one_line(&says))
    });
    let plan = store.select(move |model| select::plan(model, thread));
    let queued = store.select(move |model| {
        let thread = model.threads.get(&thread);
        thread.map_or(0, |thread| thread.queue.len())
    });
    let wide = move |from: f32| computed(move || width.get() >= from);
    let (counts, says) = (wide(COUNTS_FROM), wide(SAID_FROM));
    let count = |says: Text| {
        says.flex_shrink_0()
            .text_size(px(COUNT_SIZE))
            .number_of_lines(1)
            .tabular_nums()
            .text_color(move || theme().muted_foreground)
    };

    let row = button()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        // The cell that sends or stops is over the end.
        .pr(px(BAR_CELL_WIDTH + GAP))
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border);
    let what = view()
        .flex_row()
        .items_center()
        .min_w(px(0.0))
        .map(|what| {
            what.max_w(move || {
                if says.get() {
                    relative(DOING_SHARE)
                } else {
                    relative(1.0)
                }
            })
        })
        .child(
            view()
                .w(px(MARK_COLUMN))
                .flex_shrink_0()
                .items_center()
                .child(status_mark(move || status.get())),
        )
        .child(
            text(move || doing.get())
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || doing_color(status.get())),
        );
    let said = move || {
        view()
            .flex_1()
            .min_w(px(0.0))
            .flex_row()
            .items_center()
            .gap(px(ICON_GAP))
            .tooltip(hint(move || words.get().1))
            .child(Icon::Edit.view(ICON_SIZE).text_color(move || {
                if words.with(|(typed, _)| *typed) {
                    theme().primary
                } else {
                    tokens::text_faint()
                }
            }))
            .child(
                text(move || words.get().1)
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground),
            )
    };
    pressable!(row, card)
        .accessibility_label("Working")
        .on_press(move || store.focus_composer(thread))
        .child(what)
        .child(when(says, said).otherwise(|| view().flex_1()))
        .child(when(
            move || counts.get() && queued.get() > 0,
            move || {
                count(text(move || {
                    SharedString::from(format!("{} queued", queued.get()))
                }))
            },
        ))
        .child(when(
            move || counts.get() && plan.get().is_some(),
            move || {
                let steps = move || {
                    let (done, all) = plan.get().unwrap_or_default();
                    SharedString::from(format!("{done}/{all}"))
                };
                view()
                    .flex_shrink_0()
                    .flex_row()
                    .items_center()
                    .gap(px(ICON_GAP))
                    .child(Icon::Check.view(ICON_SIZE).text_color(tokens::text_faint))
                    .child(count(text(steps)))
            },
        ))
        .child(
            count(text(move || elapsed.get()))
                .w(px(TIME_WIDTH))
                .text_right(),
        )
        .child(when(runs, move || light(width)))
}

/// A light that runs along the top of the line for as long as it shows.
fn light(width: ReadSignal<f32>) -> View {
    let along = animated_value(0.0);
    along.keyframes(
        [Keyframe::new(0.0), Keyframe::new(1.0)],
        KeyframeTiming::new(LIGHT_MS)
            .easing(Easing::EaseInOut)
            .infinite()
            .frame_rate(LIGHT_RATE),
    );
    view()
        .absolute()
        .top(px(-CHROME_BORDER_WIDTH))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(LIGHT_HEIGHT))
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        // Made anew as the tab gets another width.
        .child(dynamic(move || {
            let (whole, long) = (width.get(), width.get() * LIGHT_SHARE);
            let at = along.interpolate(&[0.0, 1.0], &[-long, whole]);
            view()
                .w(px(long))
                .h_full()
                .bg(move || theme().primary)
                .bind_translate_x(&at)
        }))
}

/// Text of several lines as one.
pub(super) fn one_line(text: &str) -> SharedString {
    text.split_whitespace().collect::<Vec<_>>().join(" ").into()
}
