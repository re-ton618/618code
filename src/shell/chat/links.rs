//! The links in what an agent writes: which there are, and what a press on
//! one does. Those to the web and to mail open in the user's own programs.
//! Any other, a path in the project before all, is no link here but the text
//! it has: nothing else is ever opened on an agent's word.

use nsh_base::MarkdownOptions;
use nsh_base::text_view::{Block, Document, Inline, Parser, TextViewLinkPressEvent};
use nsh_core::prelude::*;

const SCHEMES: [&str; 3] = ["http", "https", "mailto"];
/// What a link's address comes after, however it is written. The bare ones
/// that Markdown finds by itself all lead out.
const BEFORE_ADDRESS: [&str; 3] = ["](", "]:", "<"];

/// How a text view is given a text.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Written {
    /// As it is: every link in it leads out. The view reads on from where it
    /// was as such a text grows.
    Markdown(SharedString),
    /// Read here, without the links that lead nowhere. It is read whole each
    /// time, so only what may have one is.
    Read(Document),
}

impl Written {
    pub(super) fn of(text: SharedString, options: MarkdownOptions) -> Self {
        if !may_lead_nowhere(&text) {
            return Self::Markdown(text);
        }
        let mut document = Parser::new().options(options).markdown(&text);
        let notes = document.footnotes.iter_mut();
        let blocks = notes.flat_map(|note| &mut note.children);
        blocks.chain(&mut document.blocks).for_each(keep_in_block);
        Self::Read(document)
    }
}

/// Opens the link that was pressed, if it leads out: a footnote's number
/// tells of a press too.
pub(super) fn follow(press: &TextViewLinkPressEvent) {
    if leads_out(&press.url) {
        drop(open_url(press.url.to_string()));
    }
}

fn leads_out(address: &str) -> bool {
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| SCHEMES.iter().any(|out| out.eq_ignore_ascii_case(scheme)))
}

/// Whether a link in `text` may lead anywhere but out. It says so of some
/// that have none, and never misses one.
fn may_lead_nowhere(text: &str) -> bool {
    BEFORE_ADDRESS.iter().any(|before| {
        text.match_indices(before).any(|(at, _)| {
            let address = text[at + before.len()..].trim_start();
            !leads_out(address.strip_prefix('<').unwrap_or(address))
        })
    })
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
        let document = match Written::of(text.to_owned().into(), MarkdownOptions::default()) {
            Written::Read(document) => document,
            Written::Markdown(text) => Parser::new().markdown(&text),
        };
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
        assert!(links("<file:///etc/passwd>").0.is_empty());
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
