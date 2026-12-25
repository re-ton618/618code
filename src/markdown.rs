//! What an agent writes, read as the app shows it: cut at the code blocks,
//! which are drawn by themselves, and the rest as a document of NSH's.
//!
//! What is found in it is found in its text without its marks ([`plain`]),
//! and marked there ([`mark`]). Both go through a document in the same way
//! ([`walk`]), so a place in the one is that place in the other.

use nsh_base::MarkdownOptions;
use nsh_base::text_view::{Block, ColumnAlign, CustomNode, Document, Image, Inline, Parser};
use nsh_core::prelude::SharedString;

use crate::pictures::is_address;
use crate::words::{BORDER, Marks};

/// The nodes put in a document for the marks: where the one that was gone to
/// begins, which shows nothing, and code within a mark, which has the mark's
/// fill in place of its own.
pub(crate) const HERE: &str = "here";
const MARKED_CODE: &str = "marked-code";
/// And the one for a picture that has a line to itself: what it shows in words
/// is its content.
pub(crate) const PICTURE: &str = "picture";
const ADDRESS: &str = "src";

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
    let mut document = parsed(text);
    set_apart(&mut document);
    document
}

fn parsed(text: &str) -> Document {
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
/// it would show as text for a moment. Prose that nothing is added to ends in
/// a blank line: else a text view holds back what may yet become something else,
/// such as a number, which may be an item's of a list.
pub(crate) fn stretches(written: &str, streaming: bool) -> Vec<Stretch> {
    let mut stretches = Vec::new();
    let prose = |from: usize, to: usize, grows: bool, stretches: &mut Vec<Stretch>| {
        let text = written[from..to].trim_matches('\n');
        if !text.trim().is_empty() {
            let end = if grows { "" } else { "\n\n" };
            stretches.push(Stretch::Prose(format!("{text}{end}").into()));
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
                    prose(from, start, false, &mut stretches);
                    return stretches;
                }
                prose(from, start, false, &mut stretches);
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
        None if streaming => {
            let to = from + certain(&written[from..at]);
            prose(from, to, true, &mut stretches);
        }
        None => prose(from, at, false, &mut stretches),
    }
    stretches
}

/// How much of the end of a text can be shown while more of it comes: not
/// the head of a table before the line under it makes it one, nor the line that
/// says what an address is (`[a]: /tmp/a.png`) before that is whole: a picture
/// may be at it.
fn certain(text: &str) -> usize {
    let last = text.rfind('\n').map_or(0, |end| end + 1);
    let line = text[last..].trim_start_matches(' ');
    if line.starts_with('[') && !line.starts_with("[^") && line.contains("]:") {
        return last;
    }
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
        Block::Custom(node) if node.name == PICTURE => tell(Leaf::Words(&mut node.content)),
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

/// What a picture shows in words, for its place in a text: as the agent says
/// or, where it does not, by its address. One from the web shows no other way,
/// as to get it could tell whoever wrote its address what the agent had read.
pub(crate) fn says_of(image: &Image) -> &str {
    shows(&image.alt, &image.src)
}

/// The same of a picture at `address` that `says` what it shows.
pub(crate) fn shows<'a>(says: &'a str, address: &'a str) -> &'a str {
    let (says, address) = (says.trim(), address.trim());
    if !says.is_empty() {
        return says;
    }
    if !is_address(address) {
        return address;
    }
    if address
        .get(..5)
        .is_some_and(|of| of.eq_ignore_ascii_case("data:"))
    {
        return "Picture";
    }
    let name = address.trim_end_matches('/').rsplit('/').next();
    name.filter(|name| !name.is_empty()).unwrap_or(address)
}

/// Makes a block of each picture of this computer that has a line of a
/// paragraph to itself, and words of one that is among others. What the
/// document says stays as long: a line ends where a block does.
pub(crate) fn set_apart(document: &mut Document) {
    for note in &mut document.footnotes {
        set_apart_in(&mut note.children);
    }
    set_apart_in(&mut document.blocks);
}

fn set_apart_in(blocks: &mut Vec<Block>) {
    let mut at = 0;
    while let Some(block) = blocks.get_mut(at) {
        at += 1;
        match block {
            Block::Blockquote { children, .. } | Block::Details { children, .. } => {
                set_apart_in(children);
            }
            Block::List { items, .. } => {
                for item in items {
                    set_apart_in(&mut item.children);
                }
            }
            Block::Paragraph { content, align } if content.iter().any(is_picture) => {
                let apart = apart(std::mem::take(content), *align);
                let more = apart.len() - 1;
                blocks.splice(at - 1..at, apart);
                at += more;
            }
            _ => {}
        }
    }
}

fn is_picture(inline: &Inline) -> bool {
    matches!(inline, Inline::Image(image) if is_address(&image.src))
}

/// The paragraph of `content`, cut at the pictures in it.
fn apart(content: Vec<Inline>, align: ColumnAlign) -> Vec<Block> {
    let is_blank =
        |inline: &Inline| matches!(inline, Inline::Text { text } if text.trim().is_empty());
    let mut blocks = Vec::new();
    let mut words: Vec<Inline> = Vec::new();
    let paragraph = |content| Block::Paragraph { content, align };
    for line in content.split(|inline| matches!(inline, Inline::Break)) {
        let stands_alone = line.iter().any(is_picture)
            && line
                .iter()
                .all(|inline| is_picture(inline) || is_blank(inline));
        if !stands_alone {
            if !words.is_empty() {
                words.push(Inline::Break);
            }
            words.extend(line.iter().map(|inline| match inline {
                Inline::Image(image) if is_address(&image.src) => Inline::text(says_of(image)),
                inline => inline.clone(),
            }));
            continue;
        }
        if !words.is_empty() {
            blocks.push(paragraph(std::mem::take(&mut words)));
        }
        for inline in line {
            if let Inline::Image(image) = inline {
                let node = CustomNode::new(PICTURE)
                    .with_attribute(ADDRESS, &image.src)
                    .with_content(vec![Inline::text(says_of(image))]);
                blocks.push(Block::Custom(node));
            }
        }
    }
    if !words.is_empty() {
        blocks.push(paragraph(words));
    }
    blocks
}

/// Whether a picture may be in `text`, at one look: most have none.
pub(crate) fn may_show(text: &str) -> bool {
    ["![", "<img", "<IMG"]
        .iter()
        .any(|begins| text.contains(begins))
}

/// The addresses of the pictures of this computer that `text` shows, each once.
/// One among words is told of too, though that is not drawn.
pub(crate) fn pictures(text: &str) -> Vec<String> {
    fn take(inlines: &[Inline], to: &mut Vec<String>) {
        for inline in inlines {
            match inline {
                Inline::Image(image) if is_address(&image.src) && !to.contains(&image.src) => {
                    to.push(image.src.clone());
                }
                Inline::Link { content, .. } => take(content, to),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    for stretch in stretches(text, false) {
        if let Stretch::Prose(text) = stretch {
            let mut document = parsed(&text);
            walk(&mut document, &mut |leaf| {
                if let Leaf::Words(inlines) = leaf {
                    take(inlines, &mut all);
                }
            });
        }
    }
    all
}

/// Where the picture is that `node` stands for.
pub(crate) fn picture_address(node: &CustomNode) -> &str {
    node.attributes.get(ADDRESS).map_or("", String::as_str)
}

/// What `inlines` say, but for formulas and the numbers of notes.
fn write(inlines: &[Inline], plain: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text { text } | Inline::Keyboard { text } => plain.push_str(text),
            Inline::Code { code } => plain.push_str(code),
            Inline::Break => plain.push('\n'),
            Inline::Image(image) => plain.push_str(says_of(image)),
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
            Inline::Image(image) => *at += says_of(image).len(),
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
                Stretch::Prose(text) => text.trim_end_matches('\n').to_owned(),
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
    fn what_was_said_shows_to_its_end_though_it_looks_like_the_beginning_of_more() {
        for said in ["42", "So many:\n\n42", "It is\n2.", "From [0, 1)", "3 *"] {
            let last = said.lines().last().unwrap().trim_end_matches('.');
            let shown = plain_all(said);
            assert!(shown.contains(last), "{said:?}: {shown:?}");
        }
        assert_eq!(plain_all("42\n```\nx\n```"), format!("42{BORDER}x"));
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
    fn an_address_shows_nothing_before_it_is_whole() {
        let written = "![a][x] and [^1]\n\n[x]: /tmp/a.png\n[^1]: A note";
        for end in 0..=written.len() {
            let cut = cut(&written[..end], true).concat();
            assert!(!cut.contains("]: /") || cut.contains(".png"), "{cut}");
        }
        assert_eq!(cut(written, true), [written]);
    }

    #[test]
    fn the_pictures_of_a_text_are_told_as_they_are_drawn() {
        let text = "So:\n![a](/a.png)\n\n- ![b][x]\n- <img src=\"c.png\">\n\n\
            [![d](/d%20e.png)](/d.png)\n\n![a](/a.png) ![w](https://a.b/c.png)\n\n[x]: ~/b.png\n\n\
            ```\n![no](/no.png)\n```";
        assert_eq!(pictures(text), ["/a.png", "~/b.png", "c.png", "/d%20e.png"]);
    }

    #[test]
    fn code_whose_end_never_came_is_still_code() {
        assert_eq!(cut("```\nx", false), ["[] x"]);
        assert_eq!(cut("", false), [""; 0]);
    }
}
