//! The links in what an agent writes: which there are, and what a press on
//! one does. Those to the web and to mail open in the user's own programs.
//! Any other, a path in the project before all, is no link here but the text
//! it has: nothing else is ever opened on an agent's word.

use std::cell::RefCell;
use std::time::Duration;

use nsh_base::MarkdownOptions;
use nsh_base::text_view::{
    Block, Document, Inline, MarkdownStream, Parser, TextViewLinkPressEvent,
};
use nsh_core::open_url::check_url;
use nsh_core::prelude::*;
use nsh_core::time;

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
        Block::Paragraph { content, .. } | Block::Heading { content, .. } => keep(content),
        Block::Blockquote { children, .. } => children.iter_mut().for_each(keep_in_block),
        Block::List { items, .. } => {
            let children = items.iter_mut().flat_map(|item| &mut item.children);
            children.for_each(keep_in_block);
        }
        Block::Table(table) => {
            let cells = table.rows.iter_mut().flatten().chain(&mut table.head);
            cells.for_each(|cell| keep(&mut cell.content));
        }
        Block::Details {
            summary, children, ..
        } => {
            keep(summary);
            children.iter_mut().for_each(keep_in_block);
        }
        _ => {}
    }
}

/// Keeps the links that lead out, and of the others what they say.
fn keep(inlines: &mut Vec<Inline>) {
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
            | Inline::Small { content } => keep(content),
            // No link is in another.
            Inline::Link { url, content, .. } if !leads_out(url) => {
                kept.append(content);
                continue;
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
