//! What each kind of entry looks like. An entry reads itself through
//! [`crate::store::Store::entry`], so that a chunk of text that streams in
//! draws nothing but its own.
//!
//! Everything but prose is as wide as the pane and owns the line under it;
//! what follows prose owns the one over it too. So rows that follow one
//! another have one line between them.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::find::{self, Piece, marked};
use super::row::{
    self, END_PADDING, Line, Loudness, MARK_COLUMN, Mark, ROW_HEIGHT, ROW_TEXT_SIZE, Time,
};
use super::{approval, local, passed_on, prose, tools, turn};
use crate::agent::{PlanStep, StepState};
use crate::model::chat;
use crate::model::conversation::{Entry, EntryKind};
use crate::model::find::Part;
use crate::model::pasted::{self, Shortened};
use crate::model::{EntryId, Millis, Model, ThreadId};
use crate::shell::parts::{live_square, square};
use crate::shell::{Here, here};
use crate::ui::{Icon, caption, hint, pressable, tag};
use crate::words::Marks;
use crate::{format, plain, theme as tokens};

/// A message of the user's.
const SAID_PADDING_Y: f32 = 10.0;
const AGO_SIZE: f32 = 10.0;
const FILE_GAP: f32 = 12.0;
const FILE_ICON_SIZE: f32 = 10.0;
/// The row that shows the rest of a long one.
const MORE_PADDING: f32 = 8.0;
/// What the agent thought.
const THOUGHT_SIZE: f32 = 12.0;
const THOUGHT_LINE_HEIGHT: f32 = 18.0;
const THOUGHT_PADDING_Y: f32 = 8.0;
const THOUGHT_MEASURE: f32 = 700.0;
/// The least time that is told of a thought, in milliseconds.
const SHORTEST: Millis = 100;
/// A step of a plan, and how many of them are done.
const STEP_HEIGHT: f32 = 22.0;
const STEPS_PADDING_Y: f32 = 5.0;
const DONE_SIZE: f32 = 10.0;

/// The kinds of entry, as they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Said,
    Thought,
    Prose,
    Printed,
    Room,
    Tool,
    Plan,
    Approval,
    Question,
    End,
}

impl Shape {
    pub(super) fn at(model: &Model, thread: ThreadId, id: EntryId) -> Option<Self> {
        let entry = model.threads.get(&thread)?.conversation.get(id);
        entry.map(Self::of)
    }

    pub(super) fn of(entry: &Entry) -> Self {
        match &entry.kind {
            EntryKind::User { .. } => Self::Said,
            EntryKind::Thinking { .. } => Self::Thought,
            EntryKind::Assistant { .. } => Self::Prose,
            EntryKind::Printed(_) => Self::Printed,
            EntryKind::MadeRoom(_) => Self::Room,
            EntryKind::Tool(_) => Self::Tool,
            EntryKind::Plan(_) => Self::Plan,
            EntryKind::Approval { .. } => Self::Approval,
            EntryKind::Question { .. } => Self::Question,
            EntryKind::TurnEnd { .. } => Self::End,
        }
    }
}

/// The entry of `thread` at `id`, whose kind does not change. What is over
/// it may, as turns fold: `after_prose` tells whether that is prose. `flip`
/// folds or unfolds it with its row left in place.
pub(super) fn entry(
    thread: ThreadId,
    id: EntryId,
    after_prose: Memo<bool>,
    flip: impl Fn() + Clone + 'static,
) -> View {
    let Here { store, .. } = here();
    let Some(shape) = store.peek(|model| Shape::at(model, thread, id)) else {
        return view();
    };
    let drawn = match shape {
        Shape::Said => said(thread, id, flip).into_element(),
        Shape::Thought => thought(thread, id).into_element(),
        Shape::Prose => prose::prose(thread, id).into_element(),
        Shape::Printed => local::printed(thread, id).into_element(),
        Shape::Room => local::room(thread, id).into_element(),
        Shape::Tool => tools::tool(thread, id).into_element(),
        Shape::Plan => plan(thread, id).into_element(),
        Shape::Approval => approval::approval(thread, id).into_element(),
        Shape::Question => approval::question(thread, id).into_element(),
        Shape::End => turn::end(thread, id).into_element(),
    };
    view()
        .w_full()
        .style_when(
            move || after_prose.get() && shape != Shape::Prose,
            |s| s.border_t_1().border_color(move || theme().border),
        )
        .child(drawn)
}

/// What the user said, on a block of its own: a turn begins here.
fn said(thread: ThreadId, id: EntryId, flip: impl Fn() + Clone + 'static) -> View {
    let Here { store, .. } = here();
    let words = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::User { text, .. } => text.clone(),
        _ => SharedString::default(),
    });
    let marks = find::marks(thread, id, Part::Text(0));
    let short = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::User { text, .. } => pasted::shortened(text),
        _ => None,
    });
    let files = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::User { files, .. } => files.clone(),
        _ => Vec::new(),
    });
    let at = store.entry(thread, id, |entry| entry.at);
    let through_capri = store.entry(thread, id, |entry| {
        matches!(
            entry.kind,
            EntryKind::User {
                through_capri: true,
                ..
            }
        )
    });
    let says = dynamic(move || match short.get() {
        Some(short) => shortened(thread, id, short, flip.clone()).into_element(),
        None => when(
            move || words.with(|words| !words.is_empty()),
            move || as_spoken(marked(words, marks)),
        )
        .into_element(),
    });
    let says = view()
        .w_full()
        .child(says)
        .child(when(through_capri, passed_on::mark));
    users_words(says, files, move || at.get())
}

/// The strip of what the user `says`, wherever that is, and of the `files`
/// that go with it. How long ago that was, which was `at` then, is at its
/// end or, pointed at, the time.
pub(in crate::shell) fn users_words(
    says: impl IntoElement,
    files: Memo<Vec<SharedString>>,
    at: impl Fn() -> Millis + Copy + 'static,
) -> View {
    let Here { store, .. } = here();
    let (ago, moment) = (store.ago(at), store.moment(at));
    let file = |path: SharedString| {
        view()
            .tooltip(hint(format::path(&path)))
            .flex_row()
            .items_center()
            .gap(px(FILE_GAP / 2.0))
            .child(
                Icon::Attach
                    .view(FILE_ICON_SIZE)
                    .text_color(move || theme().muted_foreground),
            )
            .child(
                text(format::file_name(&path))
                    .text_size(px(ROW_TEXT_SIZE))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground),
            )
    };
    // The first line of what was said is in the middle of the mark's cell.
    let above = SAID_PADDING_Y - (ROW_HEIGHT - prose::LINE_HEIGHT) / 2.0;
    let in_line = move |cell: View| cell.mt(px(above));
    view()
        .group()
        .w_full()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .pr(px(END_PADDING))
        .child(in_line(
            view()
                .w(px(MARK_COLUMN))
                .h(px(ROW_HEIGHT))
                .items_center()
                .justify_center()
                .child(
                    Icon::ChevronRight
                        .view(12.0)
                        .text_color(move || theme().primary),
                ),
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .py(px(SAID_PADDING_Y))
                .child(says)
                .child(dynamic(move || {
                    let files = files.get();
                    (!files.is_empty()).then(|| {
                        view()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(FILE_GAP))
                            .pt(px(FILE_GAP / 2.0))
                            .children(files.into_iter().map(file).collect::<Vec<_>>())
                    })
                })),
        )
        .child(in_line(
            view()
                .h(px(ROW_HEIGHT))
                .flex_shrink_0()
                .justify_center()
                .ml(px(END_PADDING))
                // The longer of the two has its room at all times, so that
                // nothing moves as one takes the other's place.
                .child(
                    when_said(moment)
                        .opacity(0.0)
                        .group_hover(|s| s.opacity(1.0)),
                )
                .child(
                    view()
                        .absolute()
                        .right(px(0.0))
                        .h(px(ROW_HEIGHT))
                        .justify_center()
                        .group_hover(|s| s.opacity(0.0))
                        .child(when_said(ago)),
                ),
        ))
}

pub(in crate::shell) fn spoken(words: impl IntoReactive<SharedString>) -> Text {
    as_spoken(text(words))
}

fn as_spoken(words: Text) -> Text {
    words
        .text_size(px(prose::TEXT_SIZE))
        .line_height(px(prose::LINE_HEIGHT))
        .select_text()
        .text_color(move || theme().foreground)
}

/// A long message of the user's: how it begins and ends, and between them a
/// row that shows the rest once it is pressed.
fn shortened(thread: ThreadId, id: EntryId, short: Shortened, flip: impl Fn() + 'static) -> View {
    let Here { store, .. } = here();
    let unfolded = store.select(move |model| chat::unfolded(model, thread, id));
    let Shortened {
        begins,
        is_cut,
        more,
        ends,
        ends_cut,
        rest,
        length,
    } = short;
    let marks = find::marks(thread, id, Part::Text(0));
    let piece = move |piece: Memo<Piece>| as_spoken(find::marked_piece(piece, marks));
    let row = button()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(FILE_GAP / 2.0))
        // What it fills with goes past the text at both sides.
        .mx(px(-MORE_PADDING))
        .px(px(MORE_PADDING));
    let row = pressable!(row, background)
        .accessibility_label(more.clone())
        .on_press(flip)
        .child(dynamic(move || {
            if unfolded.get() {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
            .view(FILE_ICON_SIZE)
            .text_color(move || theme().muted_foreground)
        }))
        .child(
            text(more)
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        );
    view()
        .w_full()
        .child(piece(computed(move || Piece {
            text: begins.clone(),
            after: if is_cut && !unfolded.get() {
                "\u{2026}"
            } else {
                ""
            },
            ..Piece::default()
        })))
        .child(row)
        .child(piece(computed(move || {
            let (text, cut) = if unfolded.get() {
                (&rest, false)
            } else {
                (&ends, ends_cut)
            };
            Piece {
                before: if cut { "\u{2026}" } else { "" },
                text: text.clone(),
                // Both are how the message ends.
                at: length - text.len(),
                after: "",
            }
        })))
}

fn when_said(says: Memo<SharedString>) -> Text {
    caption(move || says.get(), AGO_SIZE)
        .tabular_nums()
        .text_color(tokens::text_faint)
}

/// What the agent thought, folded to a row that shows where it is.
fn thought(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let line = store.entry(thread, id, |entry| {
        let EntryKind::Thinking { text, took } = &entry.kind else {
            return Line::default();
        };
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        // While it thinks, its last line; then what it began with.
        let (mark, verb, shown, time) = match took {
            None => (
                Mark::Live,
                "Thinking",
                lines.next_back(),
                Time::Since(entry.at),
            ),
            Some(took) => (
                Mark::Of(Icon::Thinking, Loudness::Faint),
                "Thought",
                lines.next(),
                // Not every past has it.
                if *took >= SHORTEST {
                    Time::Took(*took)
                } else {
                    Time::None
                },
            ),
        };
        Line {
            mark,
            verb: verb.into(),
            note: plain::unmarked(shown.unwrap_or_default()),
            time,
            ..Line::default()
        }
    });
    row::unfolding(thread, id, line, move || {
        let words = store.entry(thread, id, |entry| match &entry.kind {
            EntryKind::Thinking { text, .. } => SharedString::from(text.clone()),
            _ => SharedString::default(),
        });
        view()
            .w_full()
            .pl(px(MARK_COLUMN))
            .pr(px(END_PADDING))
            .py(px(THOUGHT_PADDING_Y))
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                marked(words, find::marks(thread, id, Part::Text(0)))
                    .max_w(px(THOUGHT_MEASURE))
                    .text_size(px(THOUGHT_SIZE))
                    .line_height(px(THOUGHT_LINE_HEIGHT))
                    .select_text()
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()
    })
}

/// The plan of a turn, its steps marked as they are done.
fn plan(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let steps = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Plan(steps) => steps.iter().cloned().enumerate().collect::<Vec<_>>(),
        _ => Vec::new(),
    });
    let done = move || {
        steps.with(|steps| {
            let done = steps
                .iter()
                .filter(|(_, step)| step.state == StepState::Done)
                .count();
            SharedString::from(format!("{done} of {}", steps.len()))
        })
    };
    view()
        .w_full()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .h(px(ROW_HEIGHT))
                .pl(px(MARK_COLUMN))
                .pr(px(END_PADDING))
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(tag("PLAN").flex_1())
                .child(
                    caption(done, DONE_SIZE)
                        .tabular_nums()
                        .text_color(tokens::text_faint),
                ),
        )
        .child(view().w_full().py(px(STEPS_PADDING_Y)).child(each(
            steps,
            |(at, _): &(usize, PlanStep)| *at,
            move |step, _| {
                let at = step.with_untracked(|(at, _)| *at as u32);
                let marks = find::marks(thread, id, Part::Step(at));
                plan_step(computed(move || step.get().1), marks)
            },
        )))
}

fn plan_step(step: Memo<PlanStep>, marks: Memo<Marks>) -> View {
    let says = computed(move || step.with(|step| step.text.clone()));
    let state = computed(move || step.with(|step| step.state));
    view()
        .w_full()
        .h(px(STEP_HEIGHT))
        .flex_row()
        .items_center()
        .pr(px(END_PADDING))
        .child(
            view()
                .w(px(MARK_COLUMN))
                .flex_shrink_0()
                .items_center()
                .child(dynamic(move || match state.get() {
                    StepState::Waiting => square()
                        .border_1()
                        .border_color(tokens::text_faint)
                        .into_element(),
                    StepState::Doing => live_square().into_element(),
                    StepState::Done => Icon::Check
                        .view(12.0)
                        .text_color(tokens::success)
                        .into_element(),
                })),
        )
        .child(
            marked(says, marks)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || match state.get() {
                    StepState::Doing => theme().foreground,
                    StepState::Waiting | StepState::Done => theme().muted_foreground,
                }),
        )
}

/// The row under the last entry while the agent works: it is there before
/// the next entry is, and where the end of the turn will be.
pub(super) fn working(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let line = store.select(move |model| Line {
        verb: "Working".into(),
        time: model
            .threads
            .get(&thread)
            .and_then(|thread| thread.turn_began)
            .map_or(Time::None, Time::Since),
        ..Line::default()
    });
    row::plain(line)
}
