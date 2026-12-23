//! The Agents tab: every thread at once, what each does and says, and what
//! waits for the user answered in place.
//!
//! ```text
//! ┌───────────────────────────┬──────────────────────────┬─────────┬──────┬───┬───┐
//! │ THREAD                    │ NOW                      │ CHANGES │ TIME │   │   │  29
//! ├───────────────────────────┴──────────────────────────┴─────────┴──────┴───┴───┤
//! │ NEEDS YOU 2                                                                   │  29
//! │ ! Gapless playback          Wants to run cargo test…   +12 −4      3m   ◫   ■ │  45
//! │   618player · Claude Code   Checks the decoder…                               │
//! │   Allow once │ Always allow │ Deny │                                          │  32
//! │ RUNNING 3                                                                     │
//! ```
//!
//! Where the pane is narrow the changes go first, then what a thread does
//! moves under its title.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::chat::approval;
use super::parts::{MARK_SIZE, doing_color, quiet_color, status_mark};
use super::{Here, here};
use crate::model::chrome::{self, Asks, Group};
use crate::model::select::{self, ThreadLine};
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Status, ThreadId};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, caption, chrome_button, hint, pressable, strip, tag};

/// The column titles and a group's, their lines included.
const HEADER_HEIGHT: f32 = 29.0;
const COUNT_TEXT_SIZE: f32 = 10.0;
/// A thread's row, its line included; its cells at the end are square to it.
const ROW_HEIGHT: f32 = 45.0;
const PADDING: f32 = 10.0;
const MARK_GAP: f32 = 10.0;
const COLUMN_GAP: f32 = 16.0;
/// A thread's share of the room, beside what it does.
const THREAD_SHARE: f32 = 0.44;
const CHANGES_WIDTH: f32 = 72.0;
const TIME_WIDTH: f32 = 52.0;
const TITLE_SIZE: f32 = 12.0;
const LINE_SIZE: f32 = 11.0;
const CELL_ICON_SIZE: f32 = 12.0;
/// Between a group's name and its count, and between the two changes.
const TAG_GAP: f32 = 6.0;
/// From these widths on there is room for the changes, and for what a
/// thread does in a column of its own.
const CHANGES_FROM: f32 = 680.0;
const NOW_FROM: f32 = 540.0;

/// Which columns the pane has room for.
#[derive(Clone, Copy, PartialEq)]
struct Columns {
    now: bool,
    changes: bool,
}

impl Columns {
    fn of(width: f32) -> Self {
        Self {
            now: width >= NOW_FROM,
            changes: width >= CHANGES_FROM,
        }
    }
}

pub(super) fn agents() -> impl IntoElement {
    let Here { store, .. } = here();
    let width = signal(CHANGES_FROM);
    let columns = computed(move || Columns::of(width.get()));
    let none = store.select(|model| model.threads.values().all(|thread| thread.archived));
    view()
        .flex_1()
        .min_h(px(0.0))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .role(AccessibilityRole::List)
        .label("All threads")
        .child(titles(columns))
        .child(when(none, || strip("No threads yet")))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .children(Group::ALL.map(|of| group(of, columns))),
        )
}

/// A row's cells before the ones to press: `thread`, then what the pane has
/// room for. The titles are laid out as the rows are, so that they are over
/// them.
fn columns_of(
    columns: Memo<Columns>,
    mark: impl IntoElement,
    thread: impl IntoElement,
    now: impl Fn() -> AnyElement + 'static,
    changes: impl Fn() -> AnyElement + 'static,
    time: Text,
) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .child(mark)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .ml(px(MARK_GAP))
                .flex_row()
                .items_center()
                .gap(px(COLUMN_GAP))
                .child(
                    view()
                        .min_w(px(0.0))
                        .basis(px(0.0))
                        .flex_grow(move || if columns.get().now { THREAD_SHARE } else { 1.0 })
                        .child(thread),
                )
                .child(when(
                    move || columns.get().now,
                    move || {
                        view()
                            .min_w(px(0.0))
                            .basis(px(0.0))
                            .flex_grow(1.0 - THREAD_SHARE)
                            .child(now())
                    },
                ))
                .child(when(
                    move || columns.get().changes,
                    move || {
                        view()
                            .w(px(CHANGES_WIDTH))
                            .flex_shrink_0()
                            .flex_row()
                            .justify_end()
                            .gap(px(TAG_GAP))
                            .child(changes())
                    },
                ))
                .child(time.w(px(TIME_WIDTH)).flex_shrink_0().text_right()),
        )
}

fn titles(columns: Memo<Columns>) -> View {
    let border = move || theme().border;
    view()
        .w_full()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(columns_of(
            columns,
            view().w(px(MARK_SIZE)).flex_shrink_0(),
            tag("THREAD"),
            || tag("NOW").into_element(),
            || tag("CHANGES").into_element(),
            tag("TIME"),
        ))
        // Over the cells that open a thread beside and stop it.
        .child(
            view()
                .w(px(2.0 * ROW_HEIGHT))
                .h_full()
                .flex_shrink_0()
                .border_l_1()
                .border_color(border),
        )
}

/// The threads of a group under its name; nothing while it has none.
fn group(of: Group, columns: Memo<Columns>) -> View {
    let Here { store, .. } = here();
    let threads = store.select(move |model| chrome::group(model, of));
    let some = computed(move || threads.with(|threads| !threads.is_empty()));
    let color = move || match of {
        Group::Waiting => tokens::warning(),
        _ => theme().muted_foreground,
    };
    view()
        .w_full()
        .child(when(some, move || {
            view()
                .w_full()
                .h(px(HEADER_HEIGHT))
                .flex_row()
                .items_center()
                .gap(px(TAG_GAP))
                .px(px(PADDING))
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .role(AccessibilityRole::Header)
                .label(of.label())
                .child(tag(of.label().to_uppercase()).text_color(color))
                .child(
                    caption(
                        move || SharedString::from(threads.with(Vec::len).to_string()),
                        COUNT_TEXT_SIZE,
                    )
                    .tabular_nums()
                    .text_color(tokens::text_faint),
                )
        }))
        .child(each(
            threads,
            |thread| *thread,
            move |thread, _| row(thread.get_untracked(), columns),
        ))
}

/// A thread, which a press opens, the cells that open it beside and stop
/// it, and under them what it waits for to be answered.
fn row(id: ThreadId, columns: Memo<Columns>) -> View {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let of = move |read: fn(&ThreadLine) -> SharedString| move || line.with(read);
    let status = computed(move || line.with(|line| line.status));
    let waits = computed(move || status.get().awaits_user());
    let runs = computed(move || status.get().in_turn());
    let border = move || theme().border;
    let one_line = |says: Text, size: f32| says.text_size(px(size)).number_of_lines(1);
    let doing = move || {
        one_line(text(of(|line| line.doing.clone())), LINE_SIZE)
            .text_color(move || doing_color(status.get()))
    };

    let thread = view()
        .w_full()
        .tooltip(hint(of(|line| line.title.clone())))
        .child(
            one_line(text(of(|line| line.title.clone())), TITLE_SIZE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if status.get() == Status::Idle {
                        theme().muted_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
        // Under the title, what it does where that has no column.
        .child(
            when(
                move || columns.get().now,
                move || {
                    one_line(
                        text(of(|line| {
                            format!("{} \u{b7} {}", line.project, line.agent).into()
                        })),
                        LINE_SIZE,
                    )
                    .text_color(move || theme().muted_foreground)
                },
            )
            .otherwise(doing),
        );
    let now = move || {
        let last = store.last_line(id);
        let asks = store.select(move |model| match chrome::asks(model, id) {
            Some(Asks::Approval { what, reason, .. }) => {
                Some(if reason.is_empty() { what } else { reason })
            }
            _ => None,
        });
        let under = move || asks.get().unwrap_or_else(|| last.get());
        view()
            .w_full()
            .tooltip(hint(move || {
                SharedString::from(format!("{}\n{}", of(|line| line.doing.clone())(), under()))
            }))
            .child(doing())
            .child(one_line(text(under), LINE_SIZE).text_color(move || theme().muted_foreground))
            .into_element()
    };
    let changes = move || {
        let changes = store.select(move |model| chrome::changes(model, id));
        let count = |sign: char, of: fn((u32, u32)) -> u32| {
            let says = move || match changes.get() {
                (0, 0) => SharedString::default(),
                changes => format!("{sign}{}", of(changes)).into(),
            };
            one_line(text(says), LINE_SIZE).tabular_nums()
        };
        view()
            .flex_row()
            .gap(px(TAG_GAP))
            .child(count('+', |(added, _)| added).text_color(tokens::success))
            .child(count('\u{2212}', |(_, removed)| removed).text_color(|| theme().destructive))
            .into_element()
    };
    let took = store.time_of(id);
    let took = one_line(text(move || took.get()), LINE_SIZE)
        .tabular_nums()
        .text_color(move || quiet_color(status.get()));

    let open = button().flex_1().min_w(px(0.0)).h_full().flex_row();
    let open = pressable!(open, card)
        .accessibility_label(of(|line| format!("Open {}", line.title).into()))
        .on_press(move || here.show(Kind::Thread(id)))
        .child(columns_of(
            columns,
            status_mark(move || status.get()),
            thread,
            now,
            changes,
            took,
        ));
    let cell = move |icon, label, tone, on_press: Box<dyn Fn()>| {
        chrome_button(icon, CELL_ICON_SIZE, label, tone, on_press)
            .w(px(ROW_HEIGHT))
            .border_l_1()
            .border_color(border)
    };
    view()
        .w_full()
        .style_when(waits, |s| s.bg(tokens::warning_tint))
        .child(
            view()
                .w_full()
                .h(px(ROW_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .border_b_1()
                .border_color(border)
                .child(open)
                .child(cell(
                    Icon::Beside,
                    "Open beside",
                    Tone::Quiet,
                    Box::new(move || here.open_aside(Kind::Thread(id), Placement::Right)),
                ))
                // Its place stays while nothing runs: the columns stand still.
                .child(
                    when(runs, move || {
                        cell(
                            Icon::Stop,
                            "Stop",
                            Tone::Danger,
                            Box::new(move || {
                                here.dispatch(Message::Threads(ThreadMessage::Stopped(id)));
                            }),
                        )
                    })
                    .otherwise(move || {
                        view()
                            .w(px(ROW_HEIGHT))
                            .h_full()
                            .flex_shrink_0()
                            .border_l_1()
                            .border_color(border)
                    }),
                ),
        )
        .child(view().w_full().bg(move || theme().card).child(answers(id)))
}

/// The cells that answer what a thread waits for; nothing while it does
/// not.
pub(super) fn answers(id: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let asks = store.select(move |model| chrome::asks(model, id));
    dynamic(move || {
        asks.get().map(|asks| {
            untracked(|| match asks {
                Asks::Approval {
                    request, always, ..
                } => approval::answers(id, request, always).into_element(),
                Asks::Question {
                    request,
                    choices,
                    many,
                    ..
                } => approval::choices(id, request, choices, many).into_element(),
            })
        })
    })
}
