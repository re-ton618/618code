//! The calls of tools: a row each, which unfolds what a command printed,
//! what was read, or what an edit changed.

use nsh_base::theme;
use nsh_core::element::KeyboardTaps;
use nsh_core::prelude::*;

use super::find::marked;
use super::prose::{self, code_line_height, code_text_size};
use super::row::{self, Line, Loudness, MONO, Mark, Outcome, Time, end_padding, mark_column};
use crate::agent::{Change, FileDiff, Tool};
use crate::model::computer;
use crate::model::conversation::{CallState, Entry, EntryKind, ToolCall};
use crate::model::{EntryId, ThreadId};
use crate::shell::{Here, here, phone};
use crate::theme as tokens;
use crate::ui::{Icon, caption};
use crate::words::Marks;

/// The most of an output that shows at once; the rest scrolls.
pub(super) fn most_height() -> f32 {
    phone::size(240.0, 320.0)
}

pub(super) const PADDING_Y: f32 = 8.0;
/// The name of a file over what changed in it.
fn path_text_size() -> f32 {
    phone::size(10.0, 12.0)
}

const PATH_PADDING_Y: f32 = 6.0;
/// The numbers of lines, up to 9999, are in the column of the marks, where that
/// has the room; the signs of a diff in the room before the code.
fn number_width() -> f32 {
    phone::size(mark_column(), 36.0)
}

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
        Tool::Command { .. } | Tool::Brought(_) => Icon::Terminal,
        Tool::Read { .. } => Icon::File,
        Tool::Search { .. } => Icon::Search,
        Tool::Edit(_) | Tool::Write(_) => Icon::Edit,
        Tool::Other { .. } => Icon::Settings,
    }
}

/// What the row of a call says.
fn line(entry: &Entry) -> Line {
    let Some(call) = call(entry) else {
        return Line::default();
    };
    let note = match &call.tool {
        Tool::Search { path, .. } if !path.is_empty() => format!("in {path}").into(),
        Tool::Other { about, .. } => about.lines().collect::<Vec<_>>().join(" \u{b7} ").into(),
        _ => SharedString::default(),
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
        target: call.tool.target(),
        code: true,
        note,
        outcome,
        time,
        ..Line::default()
    }
}

/// What came of a call that did what it should.
fn came_of(call: &ToolCall) -> Outcome {
    match &call.tool {
        Tool::Edit(files) | Tool::Write(files) => Outcome::Changed(
            files.iter().map(|file| file.added).sum(),
            files.iter().map(|file| file.removed).sum(),
        ),
        Tool::Search {
            found: Some(found), ..
        } => {
            let found = match found {
                0 => "Nothing found".into(),
                1 => "1 found".into(),
                count => SharedString::from(format!("{count} found")),
            };
            Outcome::Said(found, Loudness::Quiet)
        }
        Tool::Read {
            lines: Some((from, to)),
            ..
        } => {
            let lines = format!("Lines {from}\u{2013}{to}");
            Outcome::Said(lines.into(), Loudness::Faint)
        }
        _ => Outcome::None,
    }
}

/// A call of a tool.
pub(super) fn tool(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let line = store.entry(thread, id, line);
    row::unfolding(thread, id, line, move || body(thread, id))
}

/// What a call unfolds. More may be learned of what it does while it does
/// it: then it is drawn anew.
fn body(thread: ThreadId, id: EntryId) -> AnyElement {
    let Here { store, .. } = here();
    let tool = store.entry(thread, id, |entry| {
        call(entry).map(|call| call.tool.clone())
    });
    let failed = store.entry(thread, id, |entry| {
        call(entry).is_some_and(|call| {
            matches!(
                call.state,
                CallState::Ended {
                    succeeded: false,
                    ..
                }
            )
        })
    });
    let printed = move || {
        let output = store.entry(thread, id, |entry| {
            let output = call(entry).map(|call| call.output.trim_matches('\n').to_owned());
            SharedString::from(output.unwrap_or_default())
        });
        let running = store.entry(thread, id, |entry| {
            call(entry).is_some_and(|call| call.state == CallState::Running)
        });
        command(output, running, computed(Marks::default)).into_element()
    };
    // What a phone does not have yet is told of under this.
    let left_out = store.select(move |model| computer::left_out(model, thread, id).is_some());
    let body = move || {
        if left_out.get() {
            return view().into_element();
        }
        // Why it failed is what it printed.
        let tool = tool.get().filter(|_| !failed.get());
        untracked(|| match tool {
            Some(Tool::Edit(files) | Tool::Write(files)) => {
                diffs(&files, most_height()).into_element()
            }
            Some(Tool::Read {
                path,
                lines: Some((from, _)),
            }) => {
                let lines = store.entry(thread, id, |entry| {
                    let lines = call(entry).map(|call| call.output.trim_end_matches('\n'));
                    SharedString::from(lines.unwrap_or_default().to_owned())
                });
                read(&path, from, lines).into_element()
            }
            _ => printed(),
        })
    };
    view().w_full().child(dynamic(body)).into_element()
}

/// A box under a row, as tall as what is in it up to `most`.
fn capped(most: f32) -> Scroll {
    scroll()
        .keyboard_taps(KeyboardTaps::Handled)
        .w_full()
        .max_h(px(most))
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
}

/// What a command prints, its end in view while it runs.
pub(super) fn command(
    output: Memo<SharedString>,
    running: Memo<bool>,
    marks: Memo<Marks>,
) -> impl IntoElement {
    let says = computed(move || {
        let printed = output.get();
        match (printed.is_empty(), running.get()) {
            (true, true) => "No output yet".into(),
            (true, false) => "No output".into(),
            _ => printed,
        }
    });
    let printed = element_ref();
    effect(move || {
        output.with(|_| {});
        if running.get() {
            printed.scroll_to_end(false);
        }
    });
    capped(most_height()).element_ref(&printed).child(
        view()
            .w_full()
            .pl(px(prose::left()))
            .pr(px(end_padding()))
            .py(px(PADDING_Y))
            .child(prose::as_printed(marked(says, marks))),
    )
}

/// The lines of a file, numbered.
fn read(path: &str, from: u32, lines: Memo<SharedString>) -> impl IntoElement {
    let language: SharedString = path
        .rsplit_once('.')
        // Which lines were wanted comes after it.
        .map(|(_, end)| end.split(':').next().unwrap_or(end).to_owned())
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
    capped(most_height()).child(
        view()
            .w_full()
            .flex_row()
            .child(
                prose::printed(numbers)
                    .w(px(number_width()))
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

/// What an edit changed in each of its files, under their names where there
/// are several; each as tall as it is up to `most`.
pub(super) fn diffs(files: &[FileDiff], most: f32) -> View {
    let named = files.len() > 1;
    view().w_full().children(
        files
            .iter()
            .map(|file| {
                view()
                    .w_full()
                    .when(named, |of| {
                        of.child(
                            caption(file.path.clone(), path_text_size())
                                .w_full()
                                .pl(px(mark_column()))
                                .pr(px(end_padding()))
                                .py(px(PATH_PADDING_Y))
                                .text_color(move || theme().muted_foreground),
                        )
                    })
                    .child(diff(file, most))
            })
            .collect::<Vec<_>>(),
    )
}

/// The tint of a line of a diff.
pub(in crate::shell) fn change_tint(change: Change) -> impl Fn() -> AdaptiveColor + Copy {
    move || match change {
        Change::Same => AdaptiveColor::TRANSPARENT,
        Change::Added => tokens::success().opacity(CHANGE_TINT),
        Change::Removed => theme().destructive.opacity(CHANGE_TINT),
    }
}

pub(in crate::shell) const fn sign(change: Change) -> &'static str {
    match change {
        Change::Same => "",
        Change::Added => "+",
        Change::Removed => "\u{2212}",
    }
}

pub(in crate::shell) fn sign_color(change: Change) -> impl Fn() -> AdaptiveColor + Copy {
    move || match change {
        Change::Removed => theme().destructive,
        _ => tokens::success(),
    }
}

/// What an edit changed: the numbers and the signs of its lines, which stay
/// as the lines scroll sideways, and the lines. Their tints go up to the
/// lines over and under it.
fn diff(diff: &FileDiff, most: f32) -> Scroll {
    let cell = |says: SharedString| {
        text(says)
            .font_family(MONO)
            .text_size(px(code_text_size()))
            .line_height(px(code_line_height()))
            .number_of_lines(1)
    };
    let heads = diff.lines.iter().map(|line| {
        let change = line.change;
        view()
            .h(px(code_line_height()))
            .flex_row()
            .bg(change_tint(change))
            .child(
                cell(match line.number {
                    0 => SharedString::default(),
                    number => number.to_string().into(),
                })
                .w(px(number_width()))
                .pr(px(NUMBER_PADDING))
                .text_right()
                .text_color(tokens::text_faint),
            )
            .child(
                cell(sign(change).into())
                    .w(px(SIGN_WIDTH))
                    .text_center()
                    .text_color(sign_color(change)),
            )
    });
    let lines = diff.lines.iter().map(|line| {
        view()
            .h(px(code_line_height()))
            .flex_row()
            .pr(px(end_padding()))
            .bg(change_tint(line.change))
            .child(
                cell(line.text.clone())
                    .whitespace_nowrap()
                    .select_text()
                    .text_color(move || theme().foreground),
            )
    });
    capped(most).child(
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
                scroll()
                    .keyboard_taps(KeyboardTaps::Handled)
                    .horizontal()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        view()
                            .min_w(relative(1.0))
                            .children(lines.collect::<Vec<_>>()),
                    ),
            ),
    )
}
