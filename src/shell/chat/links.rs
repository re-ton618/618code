//! The links in what an agent writes: which there are, and what a press on
//! one does. Those to the web and to mail open in the user's own programs.
//! Any other, a path in the project before all, is no link here but the text
//! it has: nothing else is ever opened on an agent's word. A picture from the
//! web is a link to it, whatever this NSH could get. One of this computer shows
//! where it has a line to itself ([`markdown::set_apart`]), and is what it
//! shows in words anywhere else.

use std::cell::RefCell;
use std::time::Duration;

use nsh_base::MarkdownOptions;
use nsh_base::text_view::{
    Block, Document, Inline, MarkdownStream, Parser, TextViewLinkPressEvent,
};
use nsh_core::open_url::check_url;
use nsh_core::prelude::*;
use nsh_core::time;

use crate::markdown::{self, says_of};
use crate::pictures::is_address;

const SCHEMES: [&str; 3] = ["http", "https", "mailto"];
/// Pressed again so soon, a link was pressed twice at once, as a word is to
/// select it.
const SAME_PRESS: Duration = Duration::from_millis(500);

/// Reads one text as it grows, for one text view, and leaves out the links
/// that do not lead out. Only the end that may have changed is read again.
pub(super) fn reader(options: MarkdownOptions) -> impl Fn(SharedString) -> Document {
    let stream = RefCell::new(MarkdownStream::new(Parser::new().options(options)));
    move |text| {
        let mut document = stream.borrow_mut().update(text);
        let notes = document.footnotes.iter_mut();
        let blocks = notes.flat_map(|note| &mut note.children);
        blocks.chain(&mut document.blocks).for_each(keep_in_block);
        markdown::set_apart(&mut document);
        document
    }
}

/// Opens the link that is pressed, once however fast it is pressed again.
/// Only one that leads out: a footnote's number tells of a press too.
pub(super) fn follow() -> impl Fn(&TextViewLinkPressEvent) {
    let last = RefCell::new(None);
    move |press| {
        if !leads_out(&press.url) {
            return;
        }
        let now = time::now();
        let before = last.replace(Some((press.url.clone(), now)));
        let again =
            before.is_some_and(|(url, at)| url == press.url && now.duration_since(at) < SAME_PRESS);
        if !again {
            drop(open_url(press.url.to_string()));
        }
    }
}

/// Whether `address` is one of the web or of mail that NSH does open.
fn leads_out(address: &str) -> bool {
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| SCHEMES.iter().any(|out| out.eq_ignore_ascii_case(scheme)))
        && check_url(address).is_ok()
}

fn keep_in_block(block: &mut Block) {
    match block {
        Block::Paragraph { content, .. } => keep(content, Within::Paragraph),
        Block::Heading { content, .. } => keep(content, Within::Text),
        Block::Blockquote { children, .. } => children.iter_mut().for_each(keep_in_block),
        Block::List { items, .. } => {
            let children = items.iter_mut().flat_map(|item| &mut item.children);
            children.for_each(keep_in_block);
        }
        Block::Table(table) => {
            let cells = table.rows.iter_mut().flatten().chain(&mut table.head);
            cells.for_each(|cell| keep(&mut cell.content, Within::Text));
        }
        Block::Details {
            summary, children, ..
        } => {
            keep(summary, Within::Text);
            children.iter_mut().for_each(keep_in_block);
        }
        _ => {}
    }
}

/// What the words are in that are looked at.
#[derive(Clone, Copy, PartialEq)]
enum Within {
    /// Right in a paragraph: a picture may have a line to itself.
    Paragraph,
    Text,
    /// A link that leads out.
    Link,
}

/// Keeps the links that lead out, and of the others what they say. A picture
/// from the web is a link, unless it is in one already, and one of this
/// computer stays only right in a paragraph.
fn keep(inlines: &mut Vec<Inline>, within: Within) {
    let mut kept = Vec::with_capacity(inlines.len());
    for mut inline in inlines.drain(..) {
        match &mut inline {
            Inline::Strong { content }
            | Inline::Emphasis { content }
            | Inline::Strikethrough { content }
            | Inline::Underline { content }
            | Inline::Highlight { content, .. }
            | Inline::TextStyle { content, .. }
            | Inline::Superscript { content }
            | Inline::Subscript { content }
            | Inline::Small { content } => {
                let is_link = within == Within::Link;
                keep(content, if is_link { within } else { Within::Text });
            }
            Inline::Link { url, content, .. } => {
                let is_link = leads_out(url);
                keep(content, if is_link { Within::Link } else { within });
                if !is_link {
                    kept.append(content);
                    continue;
                }
            }
            Inline::Image(image) => {
                let says = Inline::text(says_of(image));
                if within != Within::Link && leads_out(&image.src) {
                    inline = Inline::Link {
                        url: image.src.clone(),
                        title: None,
                        content: vec![says],
                    };
                } else if within != Within::Paragraph || !is_address(&image.src) {
                    inline = says;
                }
            }
            _ => {}
        }
        kept.push(inline);
    }
    *inlines = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The addresses of the links that are left in `text`, and what it says.
    fn links(text: &str) -> (Vec<String>, String) {
        let document = reader(MarkdownOptions::default())(text.to_owned().into());
        let mut found = Vec::new();
        let mut look = vec![serde_json::to_value(&document).unwrap()];
        while let Some(value) = look.pop() {
            assert_ne!(value["type"], "image", "{text}");
            if value["type"] == "link" {
                found.push(value["url"].as_str().unwrap().to_owned());
            }
            match value {
                serde_json::Value::Object(of) => look.extend(of.into_iter().map(|(_, of)| of)),
                serde_json::Value::Array(of) => look.extend(of),
                _ => {}
            }
        }
        found.sort();
        (found, document.plain_text())
    }

    #[test]
    fn only_what_leads_out_is_a_link() {
        for (text, address) in [
            ("[a](https://a.b/c)", "https://a.b/c"),
            ("[a]( <HTTP://a.b> )", "HTTP://a.b"),
            ("[a][x]\n\n[x]: mailto:a@b.c", "mailto:a@b.c"),
            ("https://a.b", "https://a.b"),
            ("<https://a.b>", "https://a.b"),
            ("<a href=\"https://a.b\">a</a>", "https://a.b"),
        ] {
            assert_eq!(links(text).0, [address], "{text}");
        }
        for text in [
            "[a](src/a.rs)",
            "[a](/etc/passwd)",
            "[a](a.rs#L3 \"https://a.b\")",
            "[a](#top)",
            "[a](file:///etc/passwd)",
            "[a](JavaScript:alert(1))",
            "[a](&#106;avascript:alert(1))",
            "[a](\n<file:///a>)",
            "[a](vscode://file/a)",
            "[a][x]\n\n[x]: src/a.rs",
            "<a href=\"javascript:alert(1)\">a</a>",
        ] {
            let (found, says) = links(text);
            assert!(found.is_empty(), "{text}: {found:?}");
            assert_eq!(says.trim(), "a", "{text}");
        }
        // Some that Markdown finds by itself, and some that NSH opens not.
        for text in [
            "<file:///etc/passwd>",
            "xmpp:a@b.c",
            "[a](<https://a.b/c d>)",
            "[a](https://)",
            "[a](http:)",
            "[a](https://a.b:99999/)",
            "[a](https://a.b/&#10;c)",
        ] {
            let (found, _) = links(text);
            assert!(found.is_empty(), "{text}: {found:?}");
        }
    }

    #[test]
    fn a_picture_from_the_web_is_a_link_to_it() {
        for (text, address, says) in [
            ("![a](https://a.b/c.png)", Some("https://a.b/c.png"), "a"),
            ("![](HTTP://a.b/c)", Some("HTTP://a.b/c"), "HTTP://a.b/c"),
            (
                "<img src=\"https://a.b/c\" alt=\"a\">",
                Some("https://a.b/c"),
                "a",
            ),
            (
                "[![a](https://a.b/c)](https://d.e)",
                Some("https://d.e"),
                "a",
            ),
            (
                "[**![a](https://a.b/c)**](a.rs)",
                Some("https://a.b/c"),
                "a",
            ),
            ("| ![a](https://a.b/c) |\n| - |", Some("https://a.b/c"), "a"),
            ("![a](//a.b/c)", None, "a"),
            ("![a](ftp://a.b/c)", None, "a"),
        ] {
            let (found, plain) = links(text);
            assert_eq!(found.first().map(String::as_str), address, "{text}");
            assert_eq!((found.len() <= 1, plain.trim()), (true, says), "{text}");
            // It is found by that, too, and marked there.
            let whole = crate::markdown::plain_all(text);
            assert_eq!(whole.trim(), says, "{text}");
        }
    }

    #[test]
    fn a_picture_of_this_computer_shows_where_it_has_a_line_to_itself() {
        let kinds = |text: &str| {
            let document = reader(MarkdownOptions {
                preserve_line_breaks: true,
                ..MarkdownOptions::default()
            })(text.to_owned().into());
            let kinds: Vec<_> = document
                .blocks
                .iter()
                .map(|of| of.kind().to_owned())
                .collect();
            // It is found by what it shows, and marked there.
            assert_eq!(
                document.plain_text().replace("\n\n", "\n").trim(),
                crate::markdown::plain_all(text).trim(),
                "{text}"
            );
            kinds.join(" ")
        };
        for (text, expected) in [
            ("![a](/b.png)", "picture"),
            ("![a](b.png)\n![c](d.png)", "picture picture"),
            ("![a](b.png) ![c](d.png)", "picture picture"),
            (
                "So:\n![a](~/b.png)\nand\nmore",
                "paragraph picture paragraph",
            ),
            ("<img src=\"/b.png\" alt=\"a\">", "picture"),
            ("![a][x]\n\n[x]: file:///b.png", "picture"),
            // A link that leads nowhere is what it has.
            ("[![a](/b.png)](/b.png)", "picture"),
            ("[![a](/b.png)](https://a.b)", "paragraph"),
            ("See ![a](/b.png) here", "paragraph"),
            ("**![a](/b.png)**", "paragraph"),
            ("![](/c/b.png) is it", "paragraph"),
            ("# ![a](/b.png)", "heading"),
            ("| ![a](/b.png) |\n| - |", "table"),
        ] {
            assert_eq!(kinds(text), expected, "{text}");
        }
    }

    #[test]
    fn a_text_that_grows_reads_as_one_that_is_whole() {
        let text = "See [one](src/one.rs).\n\n- [two](https://two.com)\n- `Vec<u8>`\n\n\
            [three][x] and [four](src/four.rs)\n\n[x]: src/three.rs";
        let read = reader(MarkdownOptions::default());
        for end in 0..=text.len() {
            let part = SharedString::from(text[..end].to_owned());
            assert_eq!(
                read(part.clone()),
                reader(MarkdownOptions::default())(part),
                "{end}"
            );
        }
    }

    #[test]
    fn a_link_that_leads_nowhere_is_its_text_wherever_it_is() {
        for around in [
            "# {}",
            "- one\n  - {}",
            "> {}",
            "| A | {} |\n| - | - |\n| 1 | {} |",
            "**so *{}***",
            "Look[^1]\n\n[^1]: {}",
            "<details><summary>{}</summary>\n\n{}\n\n</details>",
        ] {
            let text = around.replace("{}", "[one](src/one.rs) and [two](https://two.com)");
            let (found, says) = links(&text);
            assert!(!found.is_empty(), "{text}");
            assert!(found.iter().all(|url| url == "https://two.com"), "{text}");
            assert!(says.contains("one and two"), "{text}: {says}");
        }
    }
}
