//! A row of the conversation: what was done, in the columns every row has,
//! so that those one under another read as one table.
//!
//! ```text
//! │ ■ │ Ran      │ pnpm test auth   why            │ 26 passed │ 4.2s │
//!   32  60         the rest                          fits        44
//! ```

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::find::{in_line, marked};
use crate::agent::Millis;
use crate::model::chat::{self, Message as ChatMessage};
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::parts::live_square;
use crate::shell::{Here, here};
use crate::ui::{Icon, hint, pressable};
use crate::words::Marks;
use crate::{format, theme as tokens};

/// The column of the marks, at the left of everything in a conversation:
/// all text begins after it.
pub(super) const MARK_COLUMN: f32 = 32.0;
/// What is right of the last column.
pub(super) const END_PADDING: f32 = 12.0;
/// A row without its line.
pub(super) const ROW_HEIGHT: f32 = 28.0;
pub(super) const ROW_TEXT_SIZE: f32 = 11.0;
pub(in crate::shell) const MONO: &str = "monospace";
const VERB_WIDTH: f32 = 60.0;
/// "1m 04s" stands still as it counts.
pub(super) const TIME_WIDTH: f32 = 44.0;
const TIME_TEXT_SIZE: f32 = 10.0;
pub(super) const COLUMN_GAP: f32 = 10.0;
const ICON_SIZE: f32 = 12.0;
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

/// How long something took: "0.3s", then as [`format::elapsed`].
pub(super) fn took(time: Millis) -> SharedString {
    if time < SHORT {
        format!("{}.{}s", time.max(0) / 1_000, time.max(0) % 1_000 / 100).into()
    } else {
        format::elapsed(time)
    }
}

/// The columns of a row that says `line`.
pub(super) fn columns(line: Memo<Line>) -> View {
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
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .pr(px(END_PADDING))
        .child(mark_cell(move || mark.get()))
        .child(
            text(move || line.with(|line| line.verb.clone()))
                .w(px(VERB_WIDTH))
                .flex_shrink_0()
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
        .child(
            marked(target, marks(0))
                .min_w(px(0.0))
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .style_when(code, |s| s.font_family(MONO))
                .text_color(move || theme().foreground)
                .tooltip(hint(move || line.with(|line| line.target.clone()))),
        )
        .child(
            marked(note, marks(1))
                .flex_1()
                .min_w(px(0.0))
                .ml(move || {
                    let alone = line.with(|line| line.target.is_empty());
                    px(if alone { 0.0 } else { COLUMN_GAP })
                })
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(tokens::text_faint),
        )
        .child(dynamic(move || outcome_cell(outcome.get())))
        .child(
            text(move || match time.get() {
                Time::None => SharedString::default(),
                Time::Since(_) => live.get(),
                Time::Took(time) => took(time),
            })
            .w(px(TIME_WIDTH))
            .flex_shrink_0()
            .text_right()
            .text_size(px(TIME_TEXT_SIZE))
            .tabular_nums()
            .number_of_lines(1)
            .text_color(tokens::text_faint),
        )
}

/// The cell of a mark, as tall as what it is in.
pub(super) fn mark_cell(mark: impl Fn() -> Mark + 'static) -> View {
    view()
        .w(px(MARK_COLUMN))
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(dynamic(move || match mark() {
            Mark::Live => live_square().into_element(),
            Mark::Of(icon, loudness) => icon
                .view(ICON_SIZE)
                .text_color(move || loudness.color())
                .into_element(),
        }))
}

pub(super) fn outcome_cell(outcome: Outcome) -> View {
    let figure = |says: SharedString, loudness: Loudness| {
        text(says)
            .text_size(px(ROW_TEXT_SIZE))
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
        .child(columns(line))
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
                .child(columns(line)),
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
