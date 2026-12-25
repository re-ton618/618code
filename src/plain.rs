//! Markdown as one line of plain text, for a row that has room for no more.

use nsh_core::prelude::SharedString;

use crate::markdown;

/// The longest a line gets. No row shows more, so one that grows past it,
/// as an agent writes it, is not drawn again.
const MOST_LETTERS: usize = 240;

/// `line` without the marks in it: of code, of emphasis, of links and of
/// pictures, which are what they show.
pub(crate) fn unmarked(line: &str) -> SharedString {
    let mut plain = String::with_capacity(line.len().min(4 * MOST_LETTERS));
    let mut left = MOST_LETTERS;
    let mut in_code = false;
    let mut before = ' ';
    let mut rest = line;
    while let Some(letter) = rest.chars().next() {
        let from = rest;
        rest = &rest[letter.len_utf8()..];
        let after = rest.chars().next().unwrap_or(' ');
        // A star with the same on both of its sides multiplies.
        let multiplies =
            before.is_alphanumeric() && after.is_alphanumeric() || before == ' ' && after == ' ';
        match letter {
            '`' => {
                in_code = !in_code;
                continue;
            }
            '*' if !in_code && !multiplies => {
                before = letter;
                continue;
            }
            '!' if !in_code && after == '[' => {
                if let Some((says, address, end)) = link(rest) {
                    let shows = unmarked(markdown::shows(says, address));
                    plain.push_str(&shows);
                    left = left.saturating_sub(shows.len());
                    rest = &rest[end..];
                    before = ')';
                    continue;
                }
            }
            '[' if !in_code => {
                if let Some((says, _, end)) = link(from) {
                    plain.push_str(&unmarked(says));
                    left = left.saturating_sub(says.len());
                    rest = &from[end..];
                    before = ')';
                    continue;
                }
            }
            _ => {}
        }
        if left == 0 {
            plain.push('\u{2026}');
            break;
        }
        left -= 1;
        plain.push(letter);
        before = letter;
    }
    plain.into()
}

/// What the link that `text` begins with says, where it leads, and where it
/// ends.
fn link(text: &str) -> Option<(&str, &str, usize)> {
    let says = text.find("](")?;
    let end = says + text[says..].find(')')?;
    Some((&text[1..says], &text[says + 2..end], end + 1))
}

/// The last line of `text` that is a sentence of its own, else its last
/// title, entry of a list or lead to one. Code and tables are neither.
pub(crate) fn last_line(text: &str) -> Option<SharedString> {
    let (mut prose, mut other) = (None, None);
    let mut in_code = false;
    for whole in text.lines() {
        let line = whole.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || line.is_empty() || line.starts_with('|') {
            continue;
        }
        let said = line.trim_start_matches(['>', ' ']);
        let entry = without_marker(said);
        // What is set in goes on with an entry of a list.
        if entry.len() < said.len() || whole.starts_with("  ") || leads(said) {
            other = Some(entry);
        } else {
            prose = Some(said);
        }
    }
    prose
        .or(other)
        .filter(|line| !line.is_empty())
        .map(unmarked)
}

/// `line` without what makes it a title or an entry of a list.
fn without_marker(line: &str) -> &str {
    let numbered = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
    if numbered.len() < line.len()
        && let Some(entry) = numbered.strip_prefix(". ")
    {
        return entry;
    }
    if line.starts_with('#') {
        return line.trim_start_matches(['#', ' ']);
    }
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| line.strip_prefix(marker))
        .unwrap_or(line)
}

/// Whether it leads to what is under it: it ends in a colon, or is a title
/// set in bold.
fn leads(line: &str) -> bool {
    line.ends_with(':')
        || line
            .strip_prefix("**")
            .and_then(|line| line.strip_suffix("**"))
            .is_some_and(|title| !title.contains("**"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_in_a_line_go_and_what_they_mark_stays() {
        for (line, text) in [
            ("Reads `next` **twice**, *once*.", "Reads next twice, once."),
            ("`2 ** 3` and 3*4 and 5 * 6", "2 ** 3 and 3*4 and 5 * 6"),
            ("See [the `docs`](https://nsh.dev).", "See the docs."),
            ("An [entry] of a list[0]", "An [entry] of a list[0]"),
            ("![The `door`](/tmp/a.png)", "The door"),
            ("![](/tmp/a.png) and !important", "a.png and !important"),
        ] {
            assert_eq!(unmarked(line).as_str(), text);
        }
        let long = unmarked(&"\u{e9}".repeat(MOST_LETTERS + 5));
        assert_eq!(long.chars().count(), MOST_LETTERS + 1);
    }

    #[test]
    fn the_last_line_is_prose_where_there_is_some() {
        for (text, last) in [
            (
                "It is done.\n\nThree tests:\n\n1. one;\n2. all.",
                "It is done.",
            ),
            ("So:\n\n| A | B |\n| - | - |\n| 1 | 2 |", "So:"),
            ("Now `x`.\n\n```\ncode\n```\n", "Now x."),
            (
                "Three passes.\n\n> The *last* one draws.",
                "The last one draws.",
            ),
            ("Fixed.\n\n**What changed**\n\n- `a`\n  and b", "Fixed."),
            ("## Notes\n\n- Reads `a`", "Reads a"),
        ] {
            assert_eq!(last_line(text).as_deref(), Some(last), "{text}");
        }
        assert_eq!(last_line("```\ncode"), None);
        assert_eq!(last_line("\n\n"), None);
    }
}
