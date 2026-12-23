//! The middle of the bar: what the thread does now, for how long and in how
//! many steps, what it changed, and how much of the model's context it takes
//! as a line. With no thread open, the way to begin one.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::chrome::{self, NEARLY_USED};
use crate::model::keybinds::Action;
use crate::model::{ThreadId, select};
use crate::shell::parts::{doing_color, status_mark};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{chrome_accent_button, hint, progress};

const PADDING: f32 = 12.0;
const GAP: f32 = 10.0;
const COLUMN_GAP: f32 = 16.0;
const TEXT_SIZE: f32 = 11.0;
/// The columns that count, so that what is beside them stands still.
const TIME_WIDTH: f32 = 48.0;
const STEPS_WIDTH: f32 = 48.0;
const CONTEXT_WIDTH: f32 = 72.0;
const LINE_WIDTH: f32 = 96.0;
const CHANGES_GAP: f32 = 6.0;
/// From these widths on there is room for what it changed, for the
/// context's line, for the steps, and for the context at all: what the
/// thread does comes first.
const CHANGES_FROM: f32 = 640.0;
const LINE_FROM: f32 = 560.0;
const STEPS_FROM: f32 = 440.0;
const CONTEXT_FROM: f32 = 320.0;

pub(super) fn activity(current: Memo<Option<ThreadId>>) -> impl IntoElement {
    dynamic(move || match current.get() {
        Some(thread) => untracked(|| of_thread(thread)).into_element(),
        None => untracked(none).into_element(),
    })
}

/// No thread is open in the window.
fn none() -> View {
    let Here { store, window } = here();
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(
            text("No thread open")
                .flex_1()
                .min_w(px(0.0))
                .px(px(PADDING))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
        .child(
            chrome_accent_button("New thread", move || store.press(window, Action::NewThread))
                .border_l_1()
                .border_color(move || theme().border),
        )
}

fn of_thread(id: ThreadId) -> View {
    let Here { store, .. } = here();
    let line = store.select(move |model| select::line(model, id));
    let status = computed(move || line.with(|line| line.status));
    let runs = computed(move || status.get().in_turn());
    let doing = computed(move || line.with(|line| line.doing.clone()));
    let began = store.select(move |model| model.threads.get(&id)?.turn_began);
    let elapsed = store.elapsed(move || began.get());
    let steps = store.select(move |model| chrome::steps(model, id));
    let changes = store.select(move |model| chrome::changes(model, id));
    // In whole percents, as it is told: it grows with every word.
    let context = store.select(move |model| {
        let share = select::context_share(model, id).unwrap_or(0.0);
        (share * 100.0).round() / 100.0
    });
    let nearly = computed(move || context.get() >= NEARLY_USED);
    let width = signal(LINE_FROM);
    // A thread nothing was said in takes none.
    let context_shown = computed(move || width.get() >= CONTEXT_FROM && context.get() > 0.0);
    let line_shown = computed(move || context_shown.get() && width.get() >= LINE_FROM);
    let steps_shown = computed(move || width.get() >= STEPS_FROM);
    let changes_shown = computed(move || width.get() >= CHANGES_FROM && changes.get() != (0, 0));
    let quiet = |says: Text| {
        says.flex_shrink_0()
            .text_size(px(TEXT_SIZE))
            .number_of_lines(1)
            .text_right()
            .tabular_nums()
    };

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(COLUMN_GAP))
                .px(px(PADDING))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(GAP))
                        .tooltip(hint(move || doing.get()))
                        .child(status_mark(move || status.get()))
                        .child(
                            text(move || doing.get())
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(TEXT_SIZE))
                                .number_of_lines(1)
                                .text_color(move || doing_color(status.get())),
                        ),
                )
                .child(when(runs, move || {
                    quiet(text(move || elapsed.get()))
                        .w(px(TIME_WIDTH))
                        .text_color(move || theme().foreground)
                }))
                .child(when(
                    move || steps_shown.get() && steps.get() > 0,
                    move || {
                        quiet(text(move || {
                            SharedString::from(match steps.get() {
                                1 => "1 step".to_owned(),
                                steps => format!("{steps} steps"),
                            })
                        }))
                        .w(px(STEPS_WIDTH))
                        .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(changes_shown, move || {
                    let count = |sign: &'static str, of: fn((u32, u32)) -> u32| {
                        quiet(text(move || {
                            SharedString::from(format!("{sign}{}", of(changes.get())))
                        }))
                    };
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .gap(px(CHANGES_GAP))
                        .child(count("+", |(added, _)| added).text_color(tokens::success))
                        .child(
                            count("\u{2212}", |(_, removed)| removed)
                                .text_color(move || theme().destructive),
                        )
                }))
                .child(when(line_shown, move || {
                    view()
                        .w(px(LINE_WIDTH))
                        .flex_shrink_0()
                        .child(progress(context, nearly))
                }))
                .child(when(context_shown, move || {
                    quiet(text(move || {
                        SharedString::from(format!("{}% context", (context.get() * 100.0).round()))
                    }))
                    .w(px(CONTEXT_WIDTH))
                    .text_color(move || {
                        if nearly.get() {
                            tokens::warning()
                        } else {
                            theme().muted_foreground
                        }
                    })
                })),
        )
}
