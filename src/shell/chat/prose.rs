//! What an agent writes: Markdown in the 618 look, as it streams in.
//!
//! Code of its own lines is cut out of the text and drawn as a block of
//! this app's: a header with the language and Copy over the code. The rest
//! is NSH's text view, its parts styled by [`parts`].

use std::time::Duration;

use nsh_base::text_view::{Block, CodeBlock, Document, TextViewPart as Part, TextViewParts};
use nsh_base::{MarkdownOptions, TextViewElement, button, text_view, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::row::{END_PADDING, MARK_COLUMN, MONO};
use crate::model::conversation::EntryKind;
use crate::model::{EntryId, ThreadId};
use crate::shell::{Here, here};
use crate::ui::{caption, pressable};

/// The widest a line of prose gets: past it the eye loses the next line.
const MEASURE: f32 = 760.0;
pub(super) const TEXT_SIZE: f32 = 13.0;
pub(super) const LINE_HEIGHT: f32 = 20.0;
const PADDING_Y: f32 = 12.0;
const BLOCK_GAP: f32 = 10.0;
const HEADING_SIZES: [(Part, f32); 6] = [
    (Part::Heading1, 16.0),
    (Part::Heading2, 15.0),
    (Part::Heading3, 14.0),
    (Part::Heading4, 13.0),
    (Part::Heading5, 13.0),
    (Part::Heading6, 13.0),
];
const LIST_GAP: f32 = 4.0;
const LIST_INDENT: f32 = 18.0;
const TASK_BOX: f32 = 11.0;
const QUOTE_PADDING: f32 = 12.0;
const TABLE_TEXT_SIZE: f32 = 11.0;
const TABLE_LINE_HEIGHT: f32 = 16.0;
const TABLE_PADDING_X: f32 = 10.0;
const TABLE_PADDING_Y: f32 = 5.0;
pub(in crate::shell) const CODE_TEXT_SIZE: f32 = 11.0;
pub(in crate::shell) const CODE_LINE_HEIGHT: f32 = 17.0;
/// Code in a line of text, a little smaller than it: monospaced letters
/// look larger.
const INLINE_CODE_SIZE: f32 = 11.5;
const CODE_PADDING_X: f32 = 10.0;
const CODE_PADDING_Y: f32 = 8.0;
const CODE_HEADER_HEIGHT: f32 = 26.0;
const CODE_HEADER_TEXT_SIZE: f32 = 10.0;
/// "Copied" fits: the cell stands still as it says so.
const COPY_WIDTH: f32 = 60.0;
const COPIED_SHOWN: Duration = Duration::from_millis(1600);

/// The 618 look of a text view: square, its lines one point, its text the
/// app's. Provided over the whole conversation.
pub(super) fn parts() -> TextViewParts {
    let parts = TextViewParts::new()
        .part(Part::Root, |s| {
            s.gap(px(BLOCK_GAP))
                .text_size(px(TEXT_SIZE))
                .line_height(px(LINE_HEIGHT))
        })
        .part(Part::Blockquote, |s| {
            s.gap(px(BLOCK_GAP))
                .ps(px(QUOTE_PADDING))
                .border_color(move || theme().border)
                .text_color(move || theme().muted_foreground)
        })
        .part(Part::Alert, |s| s.rounded(px(0.0)))
        .part(Part::List, |s| s.gap(px(LIST_GAP)))
        .part(Part::ListItem, |s| s.ps(px(LIST_INDENT)))
        .part(Part::ListItemContent, |s| s.gap(px(LIST_GAP)))
        .part(Part::TaskMarker, |s| {
            s.size(px(TASK_BOX))
                .mt(px((LINE_HEIGHT - TASK_BOX) / 2.0))
                .rounded(px(0.0))
        })
        .part(Part::Code, |s| {
            s.text_size(px(INLINE_CODE_SIZE))
                .bg(move || theme().muted)
                .rounded(px(0.0))
        })
        .part(Part::Keyboard, |s| s.rounded(px(0.0)))
        .part(Part::Highlight, |s| s.rounded(px(0.0)))
        .part(Part::Image, |s| s.rounded(px(0.0)))
        .part(Part::Table, |s| {
            s.text_size(px(TABLE_TEXT_SIZE))
                .line_height(px(TABLE_LINE_HEIGHT))
        })
        .part(Part::TableHead, |s| s.bg(move || theme().card))
        .part(Part::TableCell, |s| {
            s.px(px(TABLE_PADDING_X)).py(px(TABLE_PADDING_Y))
        })
        .part(Part::TableHeaderCell, |s| s.text_size(px(TABLE_TEXT_SIZE)))
        // Its frame is drawn by whoever shows the code.
        .part(Part::CodeBlock, |s| {
            s.rounded(px(0.0))
                .border(px(0.0))
                .bg(move || AdaptiveColor::TRANSPARENT)
                .text_size(px(CODE_TEXT_SIZE))
                .line_height(px(CODE_LINE_HEIGHT))
        })
        .part(Part::CodeBlockCode, |s| {
            s.px(px(CODE_PADDING_X)).py(px(CODE_PADDING_Y))
        });
    HEADING_SIZES
        .into_iter()
        .fold(parts, |parts, (part, size)| {
            parts.part(part, move |s| {
                s.text_size(px(size)).line_height(px(LINE_HEIGHT))
            })
        })
}

/// A stretch of what the agent wrote.
#[derive(Debug, Clone, PartialEq)]
enum Stretch {
    Prose(SharedString),
    Code(Code),
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Code {
    language: SharedString,
    code: SharedString,
}

/// The fence `line` opens or closes: its character, how many of them, and
/// what comes after.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let mark = line
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let rest = line.trim_start_matches(mark);
    let length = line.len() - rest.len();
    let info = rest.trim();
    (length >= 3 && !(mark == '`' && info.contains('`'))).then_some((mark, length, info))
}

/// `written` cut at the code blocks that begin at the start of a line;
/// those within a list or a quote are the text view's. While it is still
/// being written, the end of it that may yet become a fence is held back:
/// it would show as text for a moment.
fn stretches(written: &str, streaming: bool) -> Vec<Stretch> {
    let mut stretches = Vec::new();
    let prose = |from: usize, to: usize, stretches: &mut Vec<Stretch>| {
        let text = written[from..to].trim_matches('\n');
        if !text.trim().is_empty() {
            stretches.push(Stretch::Prose(text.to_owned().into()));
        }
    };
    let code = |language: &str, from: usize, to: usize| {
        Stretch::Code(Code {
            language: language
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
                .into(),
            code: written[from..to].trim_end_matches('\n').to_owned().into(),
        })
    };
    let mut open: Option<(char, usize, &str)> = None;
    let (mut from, mut at) = (0, 0);
    for line in written.split_inclusive('\n') {
        let (start, end) = (at, at + line.len());
        at = end;
        let whole = line.ends_with('\n');
        match (open, fence(line)) {
            (None, Some(fence)) => {
                if streaming && !whole {
                    prose(from, start, &mut stretches);
                    return stretches;
                }
                prose(from, start, &mut stretches);
                open = Some(fence);
                from = end;
            }
            (Some((mark, length, language)), Some((closes, by, "")))
                if closes == mark && by >= length =>
            {
                stretches.push(code(language, from, start));
                open = None;
                from = end;
            }
            _ if streaming && !whole && matches!(line, "`" | "``" | "~" | "~~") => {
                at = start;
                break;
            }
            _ => {}
        }
    }
    let at = at.max(from);
    match open {
        Some((.., language)) => stretches.push(code(language, from, at)),
        None if streaming => prose(from, from + certain(&written[from..at]), &mut stretches),
        None => prose(from, at, &mut stretches),
    }
    stretches
}

/// How much of the end of a text can be shown while more of it comes: not
/// the head of a table before the line under it makes it one.
fn certain(text: &str) -> usize {
    let mut head = text.len();
    let mut whole = 0;
    for line in text.split_inclusive('\n').rev() {
        if !line.starts_with('|') {
            break;
        }
        head -= line.len();
        whole += usize::from(line.ends_with('\n'));
    }
    if whole < 2 { head } else { text.len() }
}

/// What the agent says, as Markdown.
pub(super) fn prose(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let stretches = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Assistant { text, streaming } => {
            let stretches = stretches(text, *streaming).into_iter();
            stretches.enumerate().collect::<Vec<_>>()
        }
        _ => Vec::new(),
    });
    view()
        .w_full()
        .pl(px(MARK_COLUMN))
        .pr(px(END_PADDING))
        .py(px(PADDING_Y))
        .child(
            view()
                .w_full()
                .max_w(px(MEASURE))
                .gap(px(BLOCK_GAP))
                .selectable(true)
                .child(each(
                    stretches,
                    |(at, stretch): &(usize, Stretch)| (*at, matches!(stretch, Stretch::Code(_))),
                    move |stretch, _| {
                        if matches!(stretch.get_untracked().1, Stretch::Code(_)) {
                            let code = computed(move || match stretch.get().1 {
                                Stretch::Code(code) => code,
                                Stretch::Prose(_) => Code::default(),
                            });
                            code_block(code).into_element()
                        } else {
                            markdown(move || match stretch.get().1 {
                                Stretch::Prose(text) => text,
                                Stretch::Code(_) => SharedString::default(),
                            })
                            .into_element()
                        }
                    },
                )),
        )
}

fn markdown(text: impl Fn() -> SharedString + 'static) -> TextViewElement {
    text_view()
        .markdown(text)
        // The app opens no browser: a link is its text. A line that ends is
        // meant to, as in any chat.
        .options(MarkdownOptions {
            links: false,
            preserve_line_breaks: true,
            ..streamed()
        })
        .selectable(true)
        .render_code_block(|block: &CodeBlock| {
            let code = Code {
                language: block.language.clone().unwrap_or_default().into(),
                code: block.code.clone().into(),
            };
            code_block(computed(move || code.clone()))
        })
}

/// A text view keeps what did not change only while it is told that its
/// text grows. Text that does not is none the worse for it.
fn streamed() -> MarkdownOptions {
    MarkdownOptions {
        streaming: true,
        ..MarkdownOptions::default()
    }
}

/// Code in the colors of its language, as wide as it is given and scrolled
/// sideways where a line is longer.
pub(super) fn highlighted(
    language: impl Fn() -> SharedString + 'static,
    code: impl Fn() -> SharedString + 'static,
) -> TextViewElement {
    text_view()
        .document(move || {
            let language = Some(language().to_string()).filter(|name| !name.is_empty());
            Document::new(vec![Block::CodeBlock(CodeBlock::new(
                language,
                code().to_string(),
            ))])
        })
        .options(streamed())
        .selectable(true)
}

/// A block of code under its language and a cell that copies it.
fn code_block(code: Memo<Code>) -> View {
    let copied = signal(0u32);
    let copy = move || {
        drop(set_clipboard_text(
            code.with_untracked(|code| code.code.to_string()),
        ));
        copied.update(|times| *times += 1);
        set_timeout(COPIED_SHOWN, move || copied.update(|times| *times -= 1));
    };
    let copy_cell = button()
        .group()
        .w(px(COPY_WIDTH))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_l_1()
        .border_color(move || theme().border);
    view()
        .w_full()
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .w_full()
                .h(px(CODE_HEADER_HEIGHT))
                .flex_row()
                .items_center()
                .select_none()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    caption(
                        move || {
                            code.with(|code| match code.language.as_str() {
                                "" => "text".into(),
                                _ => code.language.clone(),
                            })
                        },
                        CODE_HEADER_TEXT_SIZE,
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .px(px(CODE_PADDING_X))
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    pressable!(copy_cell, background)
                        .accessibility_label("Copy")
                        .on_press(copy)
                        .child(
                            text(move || if copied.get() > 0 { "Copied" } else { "Copy" })
                                .text_size(px(CODE_HEADER_TEXT_SIZE))
                                .text_color(move || theme().muted_foreground)
                                .group_hover(|s| s.text_color(move || theme().foreground)),
                        ),
                ),
        )
        .child(highlighted(
            move || code.with(|code| code.language.clone()),
            move || code.with(|code| code.code.clone()),
        ))
}

/// Plain monospaced text, as it was printed, its long lines wrapped.
pub(super) fn printed(output: impl Fn() -> SharedString + 'static) -> Text {
    text(output)
        .font_family(MONO)
        .text_size(px(CODE_TEXT_SIZE))
        .line_height(LineHeight::from(px(CODE_LINE_HEIGHT)))
        .select_text()
        .text_color(move || theme().muted_foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(written: &str, streaming: bool) -> Vec<String> {
        stretches(written, streaming)
            .into_iter()
            .map(|stretch| match stretch {
                Stretch::Prose(text) => text.to_string(),
                Stretch::Code(code) => format!("[{}] {}", code.language, code.code),
            })
            .collect()
    }

    #[test]
    fn code_is_cut_out_of_the_prose_around_it() {
        let written = "One:\n\n```ts title=\"a.ts\"\na();\n\nb();\n```\n\nTwo.\n";
        assert_eq!(cut(written, false), ["One:", "[ts] a();\n\nb();", "Two."]);
        // Within a list it stays with its item.
        let nested = "- a\n  ```\n  x\n  ```\n- b";
        assert_eq!(cut(nested, false), [nested]);
        // A longer fence holds a shorter one.
        assert_eq!(
            cut("````md\n```\nx\n```\n````", false),
            ["[md] ```\nx\n```"]
        );
    }

    #[test]
    fn a_fence_shows_only_once_it_is_one() {
        let written = "Look:\n\n```rust\nlet a = 1;\n```\nDone `x`.";
        let mut shown = 0;
        for end in 0..=written.len() {
            let cut = cut(&written[..end], true);
            assert!(!cut.concat().contains("``"), "{cut:?}");
            // Nothing that is shown goes away again.
            assert!(cut.len() >= shown, "{cut:?}");
            shown = cut.len();
        }
        assert_eq!(
            cut(written, true),
            ["Look:", "[rust] let a = 1;", "Done `x`."]
        );
    }

    #[test]
    fn a_table_shows_only_once_it_is_one() {
        let table = "So:\n\n| A | B |\n| - | - |\n| 1 | 2";
        for end in 5..=table.len() {
            let cut = cut(&table[..end], true).concat();
            assert!(!cut.contains('|') || cut.contains("| - | - |"), "{cut}");
        }
        assert_eq!(cut(table, true), [table]);
        // What ended before it was one is shown as it was written.
        assert_eq!(cut("| A", false), ["| A"]);
    }

    #[test]
    fn code_whose_end_never_came_is_still_code() {
        assert_eq!(cut("```\nx", false), ["[] x"]);
        assert_eq!(cut("", false), [""; 0]);
    }
}
