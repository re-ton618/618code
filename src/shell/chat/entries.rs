//! What each kind of entry looks like. An entry reads itself through
//! [`crate::store::Store::entry`], so that a chunk of text that streams in
//! draws nothing but its own.
//!
//! Everything but prose is as wide as the pane and owns the line under it;
//! what follows prose owns the one over it too. So rows that follow one
//! another have one line between them.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::row::{
    self, END_PADDING, Line, Loudness, MARK_COLUMN, Mark, Outcome, ROW_HEIGHT, ROW_TEXT_SIZE, Time,
    mark_cell,
};
use super::{approval, prose, tools};
use crate::agent::{PlanStep, StepState, TurnOutcome};
use crate::model::chat::{self, ChangedFile};
use crate::model::conversation::{Entry, EntryKind};
use crate::model::thread::Draft;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::parts::{live_square, square};
use crate::shell::{Here, here};
use crate::ui::{Icon, accent_button, caption, hint, tag};
use crate::{format, plain, theme as tokens};

/// A message of the user's.
const SAID_PADDING_Y: f32 = 10.0;
const AGO_SIZE: f32 = 10.0;
const FILE_GAP: f32 = 12.0;
const FILE_ICON_SIZE: f32 = 10.0;
/// What the agent thought.
const THOUGHT_SIZE: f32 = 12.0;
const THOUGHT_LINE_HEIGHT: f32 = 18.0;
const THOUGHT_PADDING_Y: f32 = 8.0;
const THOUGHT_MEASURE: f32 = 700.0;
/// A step of a plan, and how many of them are done.
const STEP_HEIGHT: f32 = 22.0;
const STEPS_PADDING_Y: f32 = 5.0;
const DONE_SIZE: f32 = 10.0;
/// The tint of the strip of a turn that failed.
const FAILED_TINT: f32 = 0.1;
const FAILED_LINE_HEIGHT: f32 = 16.0;
const CELLS_HEIGHT: f32 = 32.0;

/// The kinds of entry, as they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Said,
    Thought,
    Prose,
    Tool,
    Plan,
    Approval,
    Question,
    End,
}

impl Shape {
    pub(super) fn of(entry: &Entry) -> Self {
        match &entry.kind {
            EntryKind::User { .. } => Self::Said,
            EntryKind::Thinking { .. } => Self::Thought,
            EntryKind::Assistant { .. } => Self::Prose,
            EntryKind::Tool(_) => Self::Tool,
            EntryKind::Plan(_) => Self::Plan,
            EntryKind::Approval { .. } => Self::Approval,
            EntryKind::Question { .. } => Self::Question,
            EntryKind::TurnEnd { .. } => Self::End,
        }
    }
}

/// The entry of `thread` at `id`. What kind it is of, and what is before
/// it, does not change.
pub(super) fn entry(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let shape_at = |at: u32| {
        store.peek(|model| {
            let entry = model.threads.get(&thread)?.conversation.get(EntryId(at));
            entry.map(Shape::of)
        })
    };
    let Some(shape) = shape_at(id.0) else {
        return view();
    };
    let before = id.0.checked_sub(1).and_then(shape_at);
    let drawn = match shape {
        Shape::Said => said(thread, id).into_element(),
        Shape::Thought => thought(thread, id).into_element(),
        Shape::Prose => prose::prose(thread, id).into_element(),
        Shape::Tool => tools::tool(thread, id).into_element(),
        Shape::Plan => plan(thread, id).into_element(),
        Shape::Approval => approval::approval(thread, id).into_element(),
        Shape::Question => approval::question(thread, id).into_element(),
        Shape::End => end(thread, id).into_element(),
    };
    view()
        .w_full()
        .when(
            before == Some(Shape::Prose) && shape != Shape::Prose,
            |entry| entry.border_t_1().border_color(move || theme().border),
        )
        .child(drawn)
}

/// What the user said, on a block of its own: a turn begins here.
fn said(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let words = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::User { text, .. } => text.clone(),
        _ => SharedString::default(),
    });
    let files = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::User { files, .. } => files.clone(),
        _ => Vec::new(),
    });
    let at = store.entry(thread, id, |entry| entry.at);
    let ago = store.ago(move || at.get());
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
                .child(when(
                    move || words.with(|words| !words.is_empty()),
                    move || {
                        text(move || words.get())
                            .text_size(px(prose::TEXT_SIZE))
                            .line_height(px(prose::LINE_HEIGHT))
                            .select_text()
                            .text_color(move || theme().foreground)
                    },
                ))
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
                .child(
                    caption(move || ago.get(), AGO_SIZE)
                        .tabular_nums()
                        .text_color(tokens::text_faint),
                ),
        ))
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
                Time::Took(*took),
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
                text(move || words.get())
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
            |step, _| plan_step(computed(move || step.get().1)),
        )))
}

fn plan_step(step: Memo<PlanStep>) -> View {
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
            text(move || step.with(|step| step.text.clone()))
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

/// The end of a turn: how it ended, what it changed and how long it took.
fn end(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    // Nothing is added to a turn that ended.
    let changed = store.peek(|model| chat::changed_in_turn(model, thread, id));
    let retry = store.select(move |model| chat::retry(model, thread, id));
    let failed = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::TurnEnd {
            outcome: TurnOutcome::Failed(why),
            ..
        } => Some(why.clone()),
        _ => None,
    });

    let sum = |figure: fn(&ChangedFile) -> u32| changed.iter().map(figure).sum::<u32>();
    let (added, removed) = (sum(|file| file.added), sum(|file| file.removed));
    let files = match changed.len() {
        0 => SharedString::default(),
        1 => "1 file changed".into(),
        count => format!("{count} files changed").into(),
    };
    let some = !changed.is_empty();
    let line = store.entry(thread, id, move |entry| {
        let EntryKind::TurnEnd { outcome, took } = &entry.kind else {
            return Line::default();
        };
        let (icon, loudness, verb, note) = match outcome {
            TurnOutcome::Finished => (Icon::Check, Loudness::Good, "Finished", files.clone()),
            TurnOutcome::Stopped => (Icon::Stop, Loudness::Faint, "Stopped", files.clone()),
            TurnOutcome::Failed(why) => (Icon::Close, Loudness::Bad, "Failed", why.clone()),
        };
        Line {
            mark: Mark::Of(icon, loudness),
            verb: verb.into(),
            note,
            outcome: if some {
                Outcome::Changed(added, removed)
            } else {
                Outcome::None
            },
            time: Time::Took(*took),
            ..Line::default()
        }
    });
    view().w_full().child(dynamic(move || {
        let again = retry.get().zip(failed.get());
        untracked(|| match again {
            Some((prompt, why)) => failure(thread, why, prompt),
            None if some => {
                let changed = changed.clone();
                row::unfolding(thread, id, line, move || files_changed(&changed))
            }
            None => row::plain(line),
        })
    }))
}

/// The files a turn changed, under its last row and in its columns.
fn files_changed(files: &[ChangedFile]) -> AnyElement {
    let file = |file: &ChangedFile| {
        let line = Line {
            mark: Mark::Of(Icon::File, Loudness::Faint),
            target: file.path.clone(),
            code: true,
            outcome: Outcome::Changed(file.added, file.removed),
            ..Line::default()
        };
        row::plain(computed(move || line.clone())).bg(move || theme().card)
    };
    view()
        .w_full()
        .children(files.iter().map(file).collect::<Vec<_>>())
        .into_element()
}

/// A turn that failed, while nothing came after it: why, and once more.
fn failure(thread: ThreadId, why: SharedString, prompt: Draft) -> View {
    let Here { store, .. } = here();
    let again = move || {
        let prompted = ThreadMessage::Prompted(thread, prompt.clone());
        store.dispatch(Message::Threads(prompted));
    };
    view()
        .w_full()
        .child(
            view()
                .w_full()
                .flex_row()
                .pr(px(END_PADDING))
                .bg(move || theme().destructive.opacity(FAILED_TINT))
                .border_b_1()
                .border_color(move || theme().border)
                .child(mark_cell(|| Mark::Of(Icon::Close, Loudness::Bad)))
                .child(
                    text(why)
                        .flex_1()
                        .min_w(px(0.0))
                        .py(px((ROW_HEIGHT - FAILED_LINE_HEIGHT) / 2.0))
                        .text_size(px(ROW_TEXT_SIZE))
                        .line_height(px(FAILED_LINE_HEIGHT))
                        .select_text()
                        .text_color(move || theme().destructive),
                ),
        )
        .child(
            view()
                .w_full()
                .h(px(CELLS_HEIGHT + tokens::CHROME_BORDER_WIDTH))
                .flex_row()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    accent_button("Retry", again)
                        .border_r_1()
                        .border_color(move || theme().border),
                ),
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
