//! A row of the conversation: what was done, in the columns every row has,
//! so that those one under another read as one table.
//!
//! ```text
//! │ ■ │ Ran      │ pnpm test auth   why            │ 26 passed │ 4.2s │
//!   32  60         the rest                          fits        44
//! ```
//!
//! On a phone the verb gives its room to what follows it, whose mark tells it
//! too.

use nsh_base::{button, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::find::{in_line, marked};
use crate::agent::Millis;
use crate::model::chat::{self, Message as ChatMessage};
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::parts::live_square;
use crate::shell::{Here, here, phone};
use crate::ui::{Icon, hint, pressable};
use crate::words::Marks;
use crate::{format, theme as tokens};

/// The column of the marks, at the left of everything in a conversation:
/// all text begins after it, but for prose on a phone.
pub(super) fn mark_column() -> f32 {
    phone::size(32.0, 28.0)
}

/// What is right of the last column.
pub(super) fn end_padding() -> f32 {
    phone::size(12.0, phone::PADDING)
}

/// A row that is pressed, without its line.
pub(super) fn height() -> f32 {
    phone::size(28.0, phone::CELL_HEIGHT)
}

/// One that is only read.
pub(super) fn still_height() -> f32 {
    phone::size(28.0, 32.0)
}

pub(super) fn text_size() -> f32 {
    phone::size(11.0, 14.0)
}

pub(in crate::shell) const MONO: &str = "monospace";
const VERB_WIDTH: f32 = 60.0;
/// "1m 04s" stands still as it counts.
pub(super) const TIME_WIDTH: f32 = 44.0;

fn time_text_size() -> f32 {
    phone::size(10.0, 12.0)
}

pub(super) const COLUMN_GAP: f32 = 10.0;

fn icon_size() -> f32 {
    phone::size(12.0, 16.0)
}

const TALLER: f32 = 1.4;
/// Under this, a time is told in tenths of a second.
const SHORT: Millis = 10_000;

/// How loud something in a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Loudness {
    #[default]
    Quiet,
    Faint,
    Good,
    Bad,
    /// It waits for the user.
    Waiting,
}

impl Loudness {
    pub(super) fn color(self) -> AdaptiveColor {
        match self {
            Self::Quiet => theme().muted_foreground,
            Self::Faint => tokens::text_faint(),
            Self::Good => tokens::success(),
            Self::Bad => theme().destructive,
            Self::Waiting => tokens::warning(),
        }
    }
}

/// What is in the column of the marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mark {
    /// It goes on: a live square.
    #[default]
    Live,
    Of(Icon, Loudness),
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Outcome {
    #[default]
    None,
    Said(SharedString, Loudness),
    /// Lines added and removed.
    Changed(u32, u32),
}

/// How long it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Time {
    #[default]
    None,
    /// It goes on since.
    Since(Millis),
    Took(Millis),
}

/// What a row says.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Line {
    pub(super) mark: Mark,
    pub(super) verb: SharedString,
    /// What it was done to, and whether that is code.
    pub(super) target: SharedString,
    pub(super) code: bool,
    /// More of it, quieter, where there is room.
    pub(super) note: SharedString,
    pub(super) outcome: Outcome,
    pub(super) time: Time,
    /// What is looked for in the target and in the note.
    pub(super) marks: [Marks; 2],
}

impl Line {
    /// The user went to something in it. That may be past what shows of it.
    fn is_found(&self) -> bool {
        self.marks.iter().any(|marks| marks.now.is_some())
    }

    fn label(&self) -> SharedString {
        if self.target.is_empty() {
            self.verb.clone()
        } else {
            format!("{} {}", self.verb, self.target).into()
        }
    }
}

/// `words` on a phone have a line that is taller than they are, or what hangs
/// under it is cut.
pub(super) fn whole(words: Text) -> Text {
    if phone::is_drawn() {
        words.line_height(LineHeight::Multiple(TALLER))
    } else {
        words
    }
}

/// How long something took: "0.3s", then as [`format::elapsed`].
pub(super) fn took(time: Millis) -> SharedString {
    if time < SHORT {
        format!("{}.{}s", time.max(0) / 1_000, time.max(0) % 1_000 / 100).into()
    } else {
        format::elapsed(time)
    }
}

/// The columns of a row that says `line`, this tall.
pub(super) fn columns(line: Memo<Line>, height: f32) -> View {
    let Here { store, .. } = here();
    let mark = computed(move || line.with(|line| line.mark));
    let outcome = computed(move || line.with(|line| line.outcome.clone()));
    let code = computed(move || line.with(|line| line.code));
    let time = computed(move || line.with(|line| line.time));
    let target = computed(move || line.with(|line| line.target.clone()));
    let note = computed(move || line.with(|line| line.note.clone()));
    let marks = |at: usize| computed(move || line.with(|line| line.marks[at].clone()));
    let live = store.elapsed(move || match time.get() {
        Time::Since(since) => Some(since),
        _ => None,
    });
    let verb = whole(text(move || line.with(|line| line.verb.clone())))
        .flex_shrink_0()
        .text_size(px(text_size()))
        .number_of_lines(1)
        .text_color(move || theme().muted_foreground);
    let took = whole(text(move || match time.get() {
        Time::None => SharedString::default(),
        Time::Since(_) => live.get(),
        Time::Took(time) => took(time),
    }))
    .flex_shrink_0()
    .text_right()
    .text_size(px(time_text_size()))
    .tabular_nums()
    .number_of_lines(1)
    .text_color(tokens::text_faint);
    let (verb, took) = if phone::is_drawn() {
        let has_target = move || target.with(|target| !target.is_empty());
        let has_time = move || time.get() != Time::None;
        (
            verb.mr(px(COLUMN_GAP))
                .style_when(has_target, |s| s.hidden()),
            took.style_when(has_time, |s| s.ml(px(COLUMN_GAP))),
        )
    } else {
        (verb.w(px(VERB_WIDTH)), took.w(px(TIME_WIDTH)))
    };
    view()
        .w_full()
        .h(px(height))
        .flex_row()
        .items_center()
        .pr(px(end_padding()))
        .child(mark_cell(height, move || mark.get()))
        .child(verb)
        .child(
            whole(marked(target, marks(0)))
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .text_size(px(text_size()))
                .number_of_lines(1)
                .style_when(code, |s| s.font_family(MONO))
                .text_color(move || theme().foreground)
                .tooltip(hint(move || line.with(|line| line.target.clone()))),
        )
        .child(
            whole(marked(note, marks(1)))
                .flex_1()
                .min_w(px(0.0))
                .ml(move || {
                    let alone = line.with(|line| line.target.is_empty());
                    px(if alone { 0.0 } else { COLUMN_GAP })
                })
                .text_size(px(text_size()))
                .number_of_lines(1)
                .text_color(tokens::text_faint),
        )
        .child(dynamic(move || outcome_cell(outcome.get())))
        .child(took)
}

/// The cell of a mark, as tall as the line it is in.
pub(super) fn mark_cell(height: f32, mark: impl Fn() -> Mark + 'static) -> View {
    view()
        .w(px(mark_column()))
        .h(px(height))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(dynamic(move || match mark() {
            Mark::Live => live_square().into_element(),
            Mark::Of(icon, loudness) => icon
                .view(icon_size())
                .text_color(move || loudness.color())
                .into_element(),
        }))
}

pub(super) fn outcome_cell(outcome: Outcome) -> View {
    let figure = |says: SharedString, loudness: Loudness| {
        whole(text(says))
            .text_size(px(text_size()))
            .tabular_nums()
            .number_of_lines(1)
            .text_color(move || loudness.color())
    };
    let cell = view()
        .flex_shrink_0()
        .flex_row()
        .gap(px(COLUMN_GAP / 2.0))
        .ml(px(COLUMN_GAP));
    match outcome {
        Outcome::None => cell,
        Outcome::Said(says, loudness) => cell.child(figure(says, loudness)),
        Outcome::Changed(added, removed) => cell
            .child(figure(format!("+{added}").into(), Loudness::Good))
            .child(figure(format!("\u{2212}{removed}").into(), Loudness::Bad)),
    }
}

/// A row that unfolds nothing.
pub(super) fn plain(line: Memo<Line>) -> View {
    view()
        .w_full()
        .role(AccessibilityRole::Text)
        .label(move || line.with(Line::label))
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(is_found(line), |s| s.bg(tokens::chosen_tint))
        .child(columns(line, still_height()))
}

fn is_found(line: Memo<Line>) -> impl Fn() -> bool + Copy + 'static {
    move || line.with(Line::is_found)
}

/// A row that shows `body` under it once it is pressed. The body gives
/// itself the line under it.
pub(super) fn unfolding(
    thread: ThreadId,
    id: EntryId,
    line: Memo<Line>,
    body: impl Fn() -> AnyElement + 'static,
) -> View {
    let Here { store, .. } = here();
    let line = in_line(thread, id, line);
    let unfolded = store.select(move |model| chat::unfolded(model, thread, id));
    let row = button()
        .w_full()
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(unfolded, |s| s.bg(move || theme().card))
        .style_when(is_found(line), |s| s.bg(tokens::chosen_tint));
    view()
        .w_full()
        .child(
            pressable!(row, card)
                .accessibility_label(move || line.with(Line::label))
                .on_press(move || store.dispatch(Message::Chat(ChatMessage::Flipped(thread, id))))
                .child(columns(line, height())),
        )
        .child(when(move || unfolded.get(), body))
}

#[cfg(test)]
mod tests {
    use super::took;

    #[test]
    fn short_times_have_tenths() {
        for (time, says) in [
            (-3, "0.0s"),
            (260, "0.2s"),
            (4_200, "4.2s"),
            (64_000, "1m 04s"),
        ] {
            assert_eq!(took(time).as_str(), says);
        }
    }
}
