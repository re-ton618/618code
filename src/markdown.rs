//! What an agent writes, read as the app shows it: cut at the code blocks,
//! which are drawn by themselves, and the rest as a document of NSH's.
//!
//! What is found in it is found in its text without its marks ([`plain`]),
//! and marked there ([`mark`]). Both go through a document in the same way
//! ([`walk`]), so a place in the one is that place in the other.

use nsh_base::MarkdownOptions;
use nsh_base::text_view::{Block, CustomNode, Document, Image, Inline, Parser};
use nsh_core::prelude::SharedString;

use crate::words::{BORDER, Marks};

/// The nodes put in a document for the marks: where the one that was gone to
/// begins, which shows nothing, and code within a mark, which has the mark's
/// fill in place of its own.
pub(crate) const HERE: &str = "here";
const MARKED_CODE: &str = "marked-code";

/// How the app reads Markdown: a line that ends is meant to, as in any chat.
/// A text view keeps what did not change only while it is told that its text
/// grows. Text that does not is none the worse for it.
pub(crate) fn options() -> MarkdownOptions {
    MarkdownOptions {
        preserve_line_breaks: true,
        streaming: true,
        ..MarkdownOptions::default()
    }
}

fn read(text: &str) -> Document {
    Parser::new().options(options()).markdown(text)
}

/// A stretch of what the agent wrote.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stretch {
    Prose(SharedString),
    Code(Code),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Code {
    pub(crate) language: SharedString,
    pub(crate) code: SharedString,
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
pub(crate) fn stretches(written: &str, streaming: bool) -> Vec<Stretch> {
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

/// The text of a stretch, as it is read.
pub(crate) fn plain(stretch: &Stretch) -> String {
    let text = match stretch {
        Stretch::Code(code) => return code.code.to_string(),
        Stretch::Prose(text) => text,
    };
    says(&mut read(text))
}

fn says(document: &mut Document) -> String {
    let mut plain = String::new();
    walk(document, &mut |leaf| match leaf {
        Leaf::Gap => plain.push('\n'),
        Leaf::Words(inlines) => write(inlines, &mut plain),
        Leaf::Code { code, .. } => plain.push_str(code),
    });
    // The gap after the last block is between nothing.
    plain.truncate(plain.trim_end_matches('\n').len());
    plain
}

/// All that `text` says, in the same way, with a [`BORDER`] between two
/// stretches.
pub(crate) fn plain_all(text: &str) -> String {
    let stretches = stretches(text, false);
    let all: Vec<String> = stretches.iter().map(plain).collect();
    all.join(BORDER.encode_utf8(&mut [0; 4]))
}

/// The `document` of a prose, with those of the `marks` in it that are right
/// in its plain text.
pub(crate) fn mark(mut document: Document, marks: &Marks) -> Document {
    let marks = &marks.right_in(&says(&mut document));
    let mut at = 0;
    walk(&mut document, &mut |leaf| match leaf {
        Leaf::Gap => at += 1,
        Leaf::Words(inlines) => mark_inlines(inlines, &mut at, marks),
        Leaf::Code { code, content } => {
            if marks.within(at, code.len()) {
                mark_text(code, at, marks, words, content);
            }
            at += code.len();
        }
    });
    document
}

/// The code of a block, with those of the `marks` in it that are right.
pub(crate) fn mark_code(code: &str, marks: &Marks) -> Vec<Inline> {
    let marks = &marks.right_in(code);
    let mut content = Vec::new();
    if !marks.is_empty() {
        mark_text(code, 0, marks, words, &mut content);
    }
    content
}

/// A part of a document that has text.
enum Leaf<'a> {
    /// What is between two of them.
    Gap,
    Words(&'a mut Vec<Inline>),
    /// A block of code, and what is shown in its place.
    Code {
        code: &'a str,
        content: &'a mut Vec<Inline>,
    },
}

/// Goes through all of the document that has text, in its order.
fn walk(document: &mut Document, tell: &mut dyn FnMut(Leaf)) {
    let notes = document.footnotes.iter_mut();
    let notes = notes.flat_map(|note| &mut note.children);
    for block in document.blocks.iter_mut().chain(notes) {
        walk_block(block, tell);
        tell(Leaf::Gap);
    }
}

fn walk_block(block: &mut Block, tell: &mut dyn FnMut(Leaf)) {
    match block {
        Block::Paragraph { content, .. } | Block::Heading { content, .. } => {
            tell(Leaf::Words(content));
        }
        Block::Blockquote { children, .. } => {
            for child in children {
                walk_block(child, tell);
                tell(Leaf::Gap);
            }
        }
        Block::List { items, .. } => {
            for child in items.iter_mut().flat_map(|item| &mut item.children) {
                walk_block(child, tell);
                tell(Leaf::Gap);
            }
        }
        Block::CodeBlock(block) => tell(Leaf::Code {
            code: &block.code,
            content: &mut block.content,
        }),
        Block::Table(table) => {
            let rows = std::iter::once(&mut table.head).chain(&mut table.rows);
            for cell in rows.flatten() {
                tell(Leaf::Words(&mut cell.content));
                tell(Leaf::Gap);
            }
        }
        Block::Details {
            summary, children, ..
        } => {
            tell(Leaf::Words(summary));
            for child in children {
                tell(Leaf::Gap);
                walk_block(child, tell);
            }
        }
        _ => {}
    }
}

/// What stands in the place of a picture: none where that shows. One from the
/// web does not, as to get it could tell whoever wrote its address what the
/// agent had read.
pub(crate) fn in_place_of(image: &Image) -> Option<&str> {
    let scheme = image.src.trim_start().split_once(':').map(|(of, _)| of);
    let is_here = |of: &str| {
        ["data", "file"]
            .iter()
            .any(|is| is.eq_ignore_ascii_case(of))
    };
    let is_away = image.src.trim_start().starts_with("//") || !scheme.is_none_or(is_here);
    let says = [&image.alt, &image.src].into_iter();
    let says = says.map(|of| of.trim()).find(|of| !of.is_empty());
    says.filter(|_| is_away)
}

/// What `inlines` say, but for formulas, pictures and the numbers of notes.
fn write(inlines: &[Inline], plain: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text { text } | Inline::Keyboard { text } => plain.push_str(text),
            Inline::Code { code } => plain.push_str(code),
            Inline::Break => plain.push('\n'),
            Inline::Image(image) => plain.push_str(in_place_of(image).unwrap_or_default()),
            Inline::Strong { content }
            | Inline::Emphasis { content }
            | Inline::Strikethrough { content }
            | Inline::Underline { content }
            | Inline::Highlight { content, .. }
            | Inline::TextStyle { content, .. }
            | Inline::Superscript { content }
            | Inline::Subscript { content }
            | Inline::Small { content }
            | Inline::Link { content, .. } => write(content, plain),
            _ => {}
        }
    }
}

/// Marks what [`write`] writes of `inlines` from `at` on, and goes past it.
fn mark_inlines(inlines: &mut Vec<Inline>, at: &mut usize, marks: &Marks) {
    let mut marked = Vec::with_capacity(inlines.len());
    for mut inline in inlines.drain(..) {
        match &mut inline {
            Inline::Text { text } => {
                mark_text(text, *at, marks, words, &mut marked);
                *at += text.len();
                continue;
            }
            Inline::Code { code } => {
                let code = std::mem::take(code);
                let whole = |code: &str| Inline::Code {
                    code: code.to_owned(),
                };
                mark_text(&code, *at, marks, whole, &mut marked);
                *at += code.len();
                continue;
            }
            Inline::Keyboard { text } => {
                let text = std::mem::take(text);
                let whole = |text: &str| Inline::Keyboard {
                    text: text.to_owned(),
                };
                mark_text(&text, *at, marks, whole, &mut marked);
                *at += text.len();
                continue;
            }
            Inline::Break => *at += 1,
            Inline::Image(image) => *at += in_place_of(image).map_or(0, str::len),
            Inline::Strong { content }
            | Inline::Emphasis { content }
            | Inline::Strikethrough { content }
            | Inline::Underline { content }
            | Inline::Highlight { content, .. }
            | Inline::TextStyle { content, .. }
            | Inline::Superscript { content }
            | Inline::Subscript { content }
            | Inline::Small { content }
            | Inline::Link { content, .. } => mark_inlines(content, at, marks),
            _ => {}
        }
        marked.push(inline);
    }
    *inlines = marked;
}

fn words(text: &str) -> Inline {
    Inline::text(text)
}

/// Puts `text`, which begins at `at`, in `to`: as `whole` makes it where no
/// mark is, and in the mark's own look where one is.
fn mark_text(
    text: &str,
    at: usize,
    marks: &Marks,
    whole: impl Fn(&str) -> Inline,
    to: &mut Vec<Inline>,
) {
    for piece in marks.cut(at, text) {
        let Some(mark) = piece.mark else {
            to.push(whole(piece.text));
            continue;
        };
        if mark.here {
            to.push(Inline::Custom(CustomNode::new(HERE)));
        }
        let content = match whole(piece.text) {
            text @ Inline::Text { .. } => text,
            _ => Inline::Custom(CustomNode::new(MARKED_CODE).with_text(piece.text)),
        };
        to.push(Inline::SearchMatch {
            index: 0,
            current: mark.now,
            content: vec![content],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{Words, fold};

    /// What is marked in the prose `text`, in brackets.
    fn marked(text: &str, words: &str) -> String {
        fn write(inlines: &[Inline], out: &mut String) {
            for inline in inlines {
                match inline {
                    Inline::SearchMatch { content, .. } => {
                        out.push('[');
                        write(content, out);
                        out.push(']');
                    }
                    Inline::Strong { content }
                    | Inline::Emphasis { content }
                    | Inline::Link { content, .. } => write(content, out),
                    other => out.push_str(&other.plain_text()),
                }
            }
        }
        let plain = plain(&Stretch::Prose(text.to_owned().into()));
        let words = Words::of(words).unwrap();
        let marks = Marks {
            ranges: words.all(&fold(&plain)).collect(),
            now: None,
            words: Some(words),
        };
        let mut out = String::new();
        walk(&mut mark(read(text), &marks), &mut |leaf| match leaf {
            Leaf::Gap => out.push('|'),
            Leaf::Words(inlines) => write(inlines, &mut out),
            Leaf::Code { content, .. } => write(content, &mut out),
        });
        out
    }

    #[test]
    fn what_is_found_over_marks_is_marked_in_each_of_its_parts() {
        for (text, words, expected) in [
            (
                "Reads **the** `file` once",
                "the file",
                "Reads [the][ ][file] once|",
            ),
            (
                "Un \u{e9}t\u{e9} *\u{e9}t\u{e9}*",
                "\u{c9}T\u{c9}",
                "Un [\u{e9}t\u{e9}] [\u{e9}t\u{e9}]|",
            ),
            ("- one\n- two **o**ne\n", "one", "[one]|two [o][ne]||"),
            (
                "| a | b |\n| - | - |\n| see it | c |",
                "see",
                "a|b|[see] it|c||",
            ),
            (
                "[the docs](https://nsh.dev) say",
                "docs say",
                "the [docs][ say]|",
            ),
            ("a <foo>b</foo> see", "see", "a <foo>b</foo> [see]|"),
        ] {
            assert_eq!(marked(text, words), expected, "{text}");
        }
        // Code within a list is shown as it is marked.
        assert!(marked("- a\n  ```\n  see x\n  ```", "see").contains("[see] x"));
    }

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
