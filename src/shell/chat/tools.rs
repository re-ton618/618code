//! The calls of tools: a row each, which unfolds what a command printed,
//! what was read, or what an edit changed.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::prose::{self, CODE_LINE_HEIGHT, CODE_TEXT_SIZE};
use super::row::{self, END_PADDING, Line, Loudness, MARK_COLUMN, MONO, Mark, Outcome, Time};
use crate::agent::{Change, FileDiff, Tool};
use crate::model::conversation::{CallState, Entry, EntryKind, ToolCall};
use crate::model::{EntryId, ThreadId};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::Icon;

/// The most of an output that shows at once; the rest scrolls.
const MOST_HEIGHT: f32 = 240.0;
const PADDING_Y: f32 = 8.0;
/// The numbers of lines, up to 9999, are in the column of the marks; the
/// signs of a diff in the room before the code.
const NUMBER_PADDING: f32 = 4.0;
const SIGN_WIDTH: f32 = 10.0;
/// The tint of a line that was added or removed.
const CHANGE_TINT: f32 = 0.12;

fn call(entry: &Entry) -> Option<&ToolCall> {
    match &entry.kind {
        EntryKind::Tool(call) => Some(call),
        _ => None,
    }
}

pub(super) fn icon(tool: &Tool) -> Icon {
    match tool {
        Tool::Command { .. } => Icon::Terminal,
        Tool::Read { .. } => Icon::File,
        Tool::Search { .. } => Icon::Search,
        Tool::Edit(_) => Icon::Edit,
    }
}

/// What the row of a call says.
fn line(entry: &Entry) -> Line {
    let Some(call) = call(entry) else {
        return Line::default();
    };
    let note = match &call.tool {
        Tool::Search { path, .. } => format!("in {path}").into(),
        Tool::Command { .. } | Tool::Read { .. } | Tool::Edit(_) => SharedString::default(),
    };
    let of = |loudness| Mark::Of(icon(&call.tool), loudness);
    let (mark, verb, outcome, time) = match call.state {
        CallState::Running => (
            Mark::Live,
            call.tool.doing(),
            Outcome::None,
            Time::Since(entry.at),
        ),
        CallState::Ended {
            succeeded: true,
            took,
        } => (
            of(Loudness::Quiet),
            call.tool.verb(),
            came_of(call),
            Time::Took(took),
        ),
        CallState::Ended {
            succeeded: false,
            took,
        } => (
            of(Loudness::Bad),
            call.tool.verb(),
            Outcome::Said("Failed".into(), Loudness::Bad),
            Time::Took(took),
        ),
        CallState::Stopped => (
            of(Loudness::Faint),
            call.tool.verb(),
            Outcome::Said("Stopped".into(), Loudness::Faint),
            Time::None,
        ),
    };
    Line {
        mark,
        verb: verb.into(),
        target: call.tool.target().clone(),
        code: true,
        note,
        outcome,
        time,
    }
}

/// What came of a call that did what it should.
fn came_of(call: &ToolCall) -> Outcome {
    match &call.tool {
        Tool::Edit(diff) => Outcome::Changed(diff.added, diff.removed),
        Tool::Search { .. } => {
            let found = match call.output.lines().count() {
                0 => "No matches".into(),
                1 => "1 match".into(),
                count => SharedString::from(format!("{count} matches")),
            };
            Outcome::Said(found, Loudness::Quiet)
        }
        Tool::Read {
            lines: (from, to), ..
        } => {
            let lines = format!("Lines {from}\u{2013}{to}");
            Outcome::Said(lines.into(), Loudness::Faint)
        }
        Tool::Command { .. } => Outcome::None,
    }
}

/// A call of a tool.
pub(super) fn tool(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let line = store.entry(thread, id, line);
    row::unfolding(thread, id, line, move || body(thread, id))
}

/// What a call unfolds.
fn body(thread: ThreadId, id: EntryId) -> AnyElement {
    let Here { store, .. } = here();
    // A call is of one tool for good, and what an edit changes is known as
    // it begins.
    let tool = store.peek(|model| {
        let entry = model.threads.get(&thread)?.conversation.get(id)?;
        call(entry).map(|call| call.tool.clone())
    });
    let output = |trimmed: fn(&str) -> &str| {
        store.entry(thread, id, move |entry| {
            let output = call(entry).map(|call| trimmed(&call.output).to_owned());
            SharedString::from(output.unwrap_or_default())
        })
    };
    match tool {
        Some(Tool::Edit(changed)) => diff(&changed).into_element(),
        Some(Tool::Read {
            path,
            lines: (from, _),
        }) => read(path, from, output(|lines| lines.trim_end_matches('\n'))).into_element(),
        _ => {
            let running = store.entry(thread, id, |entry| {
                call(entry).is_some_and(|call| call.state == CallState::Running)
            });
            command(output(|printed| printed.trim_matches('\n')), running).into_element()
        }
    }
}

/// A box under a row, as tall as what is in it up to [`MOST_HEIGHT`].
fn capped() -> Scroll {
    scroll()
        .w_full()
        .max_h(px(MOST_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
}

/// What a command prints, its end in view while it runs.
fn command(output: Memo<SharedString>, running: Memo<bool>) -> impl IntoElement {
    let printed = element_ref();
    effect(move || {
        output.with(|_| {});
        if running.get() {
            printed.scroll_to_end(false);
        }
    });
    capped().element_ref(&printed).child(
        view()
            .w_full()
            .pl(px(MARK_COLUMN))
            .pr(px(END_PADDING))
            .py(px(PADDING_Y))
            .child(prose::printed(move || {
                let printed = output.get();
                match (printed.is_empty(), running.get()) {
                    (true, true) => "No output yet".into(),
                    (true, false) => "No output".into(),
                    _ => printed,
                }
            })),
    )
}

/// The lines of a file, numbered.
fn read(path: SharedString, from: u32, lines: Memo<SharedString>) -> impl IntoElement {
    let language: SharedString = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_owned())
        .unwrap_or_default()
        .into();
    let numbers = move || {
        let count = lines.with(|lines| lines.lines().count() as u32);
        SharedString::from(
            (from..from + count)
                .map(|number| number.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    };
    capped().child(
        view()
            .w_full()
            .flex_row()
            .child(
                prose::printed(numbers)
                    .w(px(MARK_COLUMN))
                    .pr(px(NUMBER_PADDING))
                    .flex_shrink_0()
                    .py(px(PADDING_Y))
                    .text_right()
                    .select_none()
                    .text_color(tokens::text_faint),
            )
            .child(
                prose::highlighted(move || language.clone(), move || lines.get())
                    .flex_1()
                    .min_w(px(0.0)),
            ),
    )
}

/// What an edit changed: the numbers and the signs of its lines, which stay
/// as the lines scroll sideways, and the lines. Their tints go up to the
/// lines over and under it.
pub(super) fn diff(diff: &FileDiff) -> Scroll {
    let tint = |change: Change| {
        move || match change {
            Change::Same => AdaptiveColor::TRANSPARENT,
            Change::Added => tokens::success().opacity(CHANGE_TINT),
            Change::Removed => theme().destructive.opacity(CHANGE_TINT),
        }
    };
    let cell = |says: SharedString| {
        text(says)
            .font_family(MONO)
            .text_size(px(CODE_TEXT_SIZE))
            .line_height(px(CODE_LINE_HEIGHT))
            .number_of_lines(1)
    };
    let heads = diff.lines.iter().map(|line| {
        let change = line.change;
        view()
            .h(px(CODE_LINE_HEIGHT))
            .flex_row()
            .bg(tint(change))
            .child(
                cell(line.number.to_string().into())
                    .w(px(MARK_COLUMN))
                    .pr(px(NUMBER_PADDING))
                    .text_right()
                    .text_color(tokens::text_faint),
            )
            .child(
                cell(
                    match change {
                        Change::Same => "",
                        Change::Added => "+",
                        Change::Removed => "\u{2212}",
                    }
                    .into(),
                )
                .w(px(SIGN_WIDTH))
                .text_center()
                .text_color(move || match change {
                    Change::Removed => theme().destructive,
                    _ => tokens::success(),
                }),
            )
    });
    let lines = diff.lines.iter().map(|line| {
        view()
            .h(px(CODE_LINE_HEIGHT))
            .flex_row()
            .pr(px(END_PADDING))
            .bg(tint(line.change))
            .child(
                cell(line.text.clone())
                    .whitespace_nowrap()
                    .select_text()
                    .text_color(move || theme().foreground),
            )
    });
    capped().child(
        view()
            .w_full()
            .flex_row()
            .child(
                view()
                    .flex_shrink_0()
                    .select_none()
                    .children(heads.collect::<Vec<_>>()),
            )
            .child(
                scroll().horizontal().flex_1().min_w(px(0.0)).child(
                    view()
                        .min_w(relative(1.0))
                        .children(lines.collect::<Vec<_>>()),
                ),
            ),
    )
}
