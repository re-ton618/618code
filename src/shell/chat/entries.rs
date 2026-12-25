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
    self, Line, Loudness, Mark, Time, end_padding, height, mark_column, still_height, text_size,
};
use super::{approval, local, passed_on, prose, tools, turn};
use crate::agent::{PlanStep, StepState};
use crate::model::chat;
use crate::model::computer::{self, Message as ComputerMessage};
use crate::model::conversation::{Entry, EntryKind};
use crate::model::find::Part;
use crate::model::pasted::{self, Shortened};
use crate::model::{EntryId, Message, Millis, Model, ThreadId};
use crate::shell::parts::{live_square, square};
use crate::shell::{Here, here, phone};
use crate::ui::{self, Icon, caption, hint, pressable, strip, tag};
use crate::words::Marks;
use crate::{format, plain, theme as tokens};

/// A message of the user's.
const SAID_PADDING_Y: f32 = 10.0;
fn ago_size() -> f32 {
    phone::size(10.0, 12.0)
}

const FILE_GAP: f32 = 12.0;
fn file_icon_size() -> f32 {
    phone::size(10.0, 13.0)
}

/// The row that shows the rest of a long one.
const MORE_PADDING: f32 = 8.0;
/// What the agent thought.
fn thought_size() -> f32 {
    phone::size(12.0, 14.0)
}

fn thought_line_height() -> f32 {
    phone::size(18.0, 21.0)
}

const THOUGHT_PADDING_Y: f32 = 8.0;
const THOUGHT_MEASURE: f32 = 700.0;
/// The least time that is told of a thought, in milliseconds.
const SHORTEST: Millis = 100;
/// A step of a plan, and how many of them are done.
fn step_height() -> f32 {
    phone::size(22.0, 30.0)
}

const STEPS_PADDING_Y: f32 = 5.0;
fn done_size() -> f32 {
    phone::size(10.0, 12.0)
}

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
        .children(phone::is_drawn().then(|| rest(thread, id)))
}

/// What of an entry the computer left out, while that would show: a phone is
/// told only how long something is that is folded at first.
fn rest(thread: ThreadId, id: EntryId) -> impl IntoElement {
    let Here { store, .. } = here();
    let left = store.select(move |model| {
        let left = computer::left_out(model, thread, id)?;
        chat::unfolded(model, thread, id).then_some(left)
    });
    let border = move || theme().border;
    dynamic(move || {
        let left = left.get()?;
        let more = format::bytes(left.letters.into());
        Some(if left.asked {
            strip(format!("{more} more, loading\u{2026}"))
                .border_b_1()
                .border_color(border)
                .into_element()
        } else {
            let show = move || {
                let wanted = ComputerMessage::EntryWanted(thread, id);
                store.dispatch(Message::Computer(wanted));
            };
            ui::button(format!("Show {more} more"), show)
                .w_full()
                .h(px(phone::CELL_HEIGHT))
                .border_b_1()
                .border_color(border)
                .into_element()
        })
    })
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
    let sending = phone::is_drawn().then(|| {
        let sending = store.select(move |model| computer::is_sending(model, thread, id));
        when(sending, || {
            caption("Sending\u{2026}", ago_size()).text_color(tokens::text_faint)
        })
    });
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
        .children(sending)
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
                    .view(file_icon_size())
                    .text_color(move || theme().muted_foreground),
            )
            .child(
                text(format::file_name(&path))
                    .text_size(px(text_size()))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground),
            )
    };
    // The first line of what was said is in the middle of the mark's cell.
    let above = SAID_PADDING_Y - (still_height() - prose::line_height()) / 2.0;
    let in_line = move |cell: View| cell.mt(px(above));
    view()
        .group()
        .w_full()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .pr(px(end_padding()))
        .child(in_line(
            view()
                .w(px(mark_column()))
                .h(px(still_height()))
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
                }))
                // It has no room beside them on a phone, nor a pointer.
                .when(phone::is_drawn(), |column| {
                    column.child(when_said(moment).pt(px(FILE_GAP / 2.0)))
                }),
        )
        .children((!phone::is_drawn()).then(|| {
            in_line(
                view()
                    .h(px(still_height()))
                    .flex_shrink_0()
                    .justify_center()
                    .ml(px(end_padding()))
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
                            .h(px(still_height()))
                            .justify_center()
                            .group_hover(|s| s.opacity(0.0))
                            .child(when_said(ago)),
                    ),
            )
        }))
}

pub(in crate::shell) fn spoken(words: impl IntoReactive<SharedString>) -> Text {
    as_spoken(text(words))
}

fn as_spoken(words: Text) -> Text {
    words
        .text_size(px(prose::text_size()))
        .line_height(px(prose::line_height()))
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
        .h(px(height()))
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
            .view(file_icon_size())
            .text_color(move || theme().muted_foreground)
        }))
        .child(
            text(more)
                .text_size(px(text_size()))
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
    caption(move || says.get(), ago_size())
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
            .pl(px(mark_column()))
            .pr(px(end_padding()))
            .py(px(THOUGHT_PADDING_Y))
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                marked(words, find::marks(thread, id, Part::Text(0)))
                    .max_w(px(THOUGHT_MEASURE))
                    .text_size(px(thought_size()))
                    .line_height(px(thought_line_height()))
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
                .h(px(still_height()))
                .pl(px(mark_column()))
                .pr(px(end_padding()))
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(tag("PLAN").flex_1())
                .child(
                    caption(done, done_size())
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
    let line = view().w_full();
    let words = marked(says, marks)
        .flex_1()
        .min_w(px(0.0))
        .text_size(px(text_size()));
    // One that is cut could be read nowhere on a phone.
    let (line, words) = if phone::is_drawn() {
        (line.min_h(px(step_height())), words)
    } else {
        (line.h(px(step_height())), words.number_of_lines(1))
    };
    line.flex_row()
        .items_center()
        .pr(px(end_padding()))
        .child(
            view()
                .w(px(mark_column()))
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
        .child(words.text_color(move || match state.get() {
            StepState::Doing => theme().foreground,
            StepState::Waiting | StepState::Done => theme().muted_foreground,
        }))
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
