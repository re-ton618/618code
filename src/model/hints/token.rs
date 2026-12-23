//! What the caret is in: a command, what may follow one, or the name of a
//! file; and how a file is written so that the agent reads it. It goes on
//! after the caret, to the end of its word.
//!
//! OMP takes a file for one after an `@` at the start or after a space, up to
//! the next space or in quotes. Brackets, quotes and stops around it are not
//! of it, so a path that has any at its ends is in quotes too.

use std::ops::Range;

use crate::model::field::byte_at;
use nsh_core::prelude::SharedString;

const QUOTES: [char; 2] = ['"', '\''];
/// What OMP cuts off a path without quotes, at its start and at its end.
const OPENING: &str = "`\"'([{<";
const CLOSING: &str = ")]}>.,;:!?\"'`";

/// What a token is to become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Of {
    Command,
    /// What may follow the command of this name.
    Choice(SharedString),
    File,
}

/// What is being written at the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) of: Of,
    /// Where it is in the text, in bytes: its mark and its quotes too.
    pub(crate) range: Range<usize>,
    /// What is of it up to the caret, without its mark.
    pub(crate) query: String,
    /// All that is of it.
    pub(crate) word: String,
}

/// What the caret is in, `caret` UTF-16 units into the text.
pub(super) fn at(text: &str, caret: u32) -> Option<Token> {
    let caret = byte_at(text, caret);
    let before = &text[..caret];
    let word_end = caret + word_len(&text[caret..]);
    let command = before.strip_prefix('/');
    if let Some(name) = command
        && !name.contains(char::is_whitespace)
    {
        let word = &text[1..word_end];
        // Another slash makes it a path.
        return (!word.contains('/')).then(|| Token {
            of: Of::Command,
            range: 0..word_end,
            query: name.to_owned(),
            word: word.to_owned(),
        });
    }
    if let Some(file) = file(text, caret, word_end) {
        return Some(file);
    }
    let line = command.filter(|line| !line.contains('\n'))?;
    let (name, after) = line.split_once(char::is_whitespace)?;
    let query = after.trim_start();
    if name.is_empty() || query.contains(char::is_whitespace) {
        return None;
    }
    let start = caret - query.len();
    Some(Token {
        of: Of::Choice(name.to_owned().into()),
        range: start..word_end,
        query: query.to_owned(),
        word: text[start..word_end].to_owned(),
    })
}

fn file(text: &str, caret: usize, word_end: usize) -> Option<Token> {
    // From the first letter of the path on to the last, in this range.
    let token = |first: usize, last: usize, range: Range<usize>| {
        let first = first + 2 * usize::from(text[first..caret].starts_with("./"));
        Token {
            of: Of::File,
            range,
            query: text[first..caret].to_owned(),
            word: text[first..last].to_owned(),
        }
    };
    let before = &text[..caret];
    let start = before.trim_end_matches(|c: char| !c.is_whitespace()).len();
    if let Some(path) = before[start..].strip_prefix('@')
        && !path.starts_with(QUOTES)
    {
        // What ends a sentence, or a bracket, is not of the path.
        let end = caret
            + text[caret..word_end]
                .trim_end_matches(|c| CLOSING.contains(c))
                .len();
        return Some(token(start + 1, end, start..end));
    }
    QUOTES.into_iter().find_map(|quote| {
        let start = before.rfind(&format!("@{quote}"))?;
        let first = start + 2;
        let begins = before[..start]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !begins || before[first..].contains([quote, '\n']) {
            return None;
        }
        let rest = &text[caret..];
        let closes = rest
            .find([quote, '\n'])
            .filter(|&at| rest[at..].starts_with(quote));
        Some(match closes {
            Some(at) => token(first, caret + at, start..caret + at + 1),
            None => token(first, word_end, start..word_end),
        })
    })
}

/// How long the word is that the text begins with, in bytes.
fn word_len(text: &str) -> usize {
    text.find(char::is_whitespace).unwrap_or(text.len())
}

/// The file or folder at `path` as it is written in a message, and how many
/// bytes before the end of that the caret goes: in a folder one goes on.
pub(super) fn mention(path: &str, is_folder: bool) -> (String, usize) {
    let path = format!("{path}{}", if is_folder { "/" } else { "" });
    let quoted = path.contains(|c: char| c.is_whitespace() || c == '@')
        || path.starts_with(|c| OPENING.contains(c))
        || path.ends_with(|c| CLOSING.contains(c));
    if !quoted {
        return (format!("@{path}"), 0);
    }
    let quote = if path.contains('"') { '\'' } else { '"' };
    (format!("@{quote}{path}{quote}"), usize::from(is_folder))
}

/// Whether a message can name a file of this path at all.
pub(crate) fn can_be_named(path: &str) -> bool {
    !path.contains(char::is_control) && !QUOTES.iter().all(|&quote| path.contains(quote))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::field::units;

    /// The token in a text at its `|`, as what it is of, itself and what is
    /// typed of it.
    fn token(text: &str) -> Option<(Of, String, String)> {
        let at = text.find('|').expect("a caret");
        let text = text.replacen('|', "", 1);
        let token = super::at(&text, units(&text[..at]))?;
        Some((token.of, text[token.range].to_owned(), token.query))
    }

    fn of(of: Of, itself: &str, query: &str) -> Option<(Of, String, String)> {
        Some((of, itself.to_owned(), query.to_owned()))
    }

    #[test]
    fn a_file_begins_a_word_and_goes_to_the_caret() {
        for (text, itself, query) in [
            ("@|", "@", ""),
            ("see @src/ma|in.rs too", "@src/main.rs", "src/ma"),
            ("(it) @ma|, or @b", "@ma", "ma"),
            ("@|x).", "@x", ""),
            ("a\n@b|", "@b", "b"),
            ("@./a|", "@./a", "a"),
            ("@node/@types|", "@node/@types", "node/@types"),
            ("see @\"my notes/a b|", "@\"my notes/a b", "my notes/a b"),
            ("@\"my no|tes/a\" b", "@\"my notes/a\"", "my no"),
            ("@\"my no|tes/a b", "@\"my notes/a", "my no"),
            ("@\"my notes/|\" too", "@\"my notes/\"", "my notes/"),
            ("@\"a b\" and @c|", "@c", "c"),
            // Letters of two, three and four bytes; the last is two units.
            (
                "\u{e4}\u{65e5}\u{1f980} @\u{65e5}\u{1f980}| x",
                "@\u{65e5}\u{1f980}",
                "\u{65e5}\u{1f980}",
            ),
            ("\u{3000}@a|", "@a", "a"),
        ] {
            assert_eq!(token(text), of(Of::File, itself, query), "{text}");
        }
        for text in [
            "me@example.com|",
            "|@a",
            "@a |",
            "@\"a b\" |",
            "@\"a\nb|",
            "\u{1f980}@a|",
        ] {
            assert_eq!(token(text), None, "{text}");
        }
        // In the middle of a letter of two units.
        assert_eq!(super::at("@\u{1f980}", 2).unwrap().query, "");
        assert_eq!(super::at("@a", 99).unwrap().query, "a");
        let token = super::at("@./a b", 3).unwrap();
        assert_eq!((token.query, token.word), (String::new(), "a".to_owned()));
    }

    #[test]
    fn a_command_begins_the_message_and_a_choice_follows_it() {
        let choice = |name: &'static str| Of::Choice(name.into());
        assert_eq!(token("/|"), of(Of::Command, "/", ""));
        assert_eq!(token("/ef|fort"), of(Of::Command, "/effort", "ef"));
        assert_eq!(token("/effort |"), of(choice("effort"), "", ""));
        assert_eq!(token("/effort  hi|"), of(choice("effort"), "hi", "hi"));
        assert_eq!(token("/effort h|i"), of(choice("effort"), "hi", "h"));
        assert_eq!(token("/review @a|"), of(Of::File, "@a", "a"));
        for text in [
            " /a|", "so /a|", "/usr/b|", "/us|r/b", "/ a|", "|/a", "/a b c|", "/a\n|",
        ] {
            assert_eq!(token(text), None, "{text}");
        }
    }

    #[test]
    fn a_path_is_written_so_that_all_of_it_is_read() {
        for (path, is_folder, written, back) in [
            ("src/main.rs", false, "@src/main.rs", 0),
            ("src", true, "@src/", 0),
            ("a b.txt", false, "@\"a b.txt\"", 0),
            ("my notes", true, "@\"my notes/\"", 1),
            ("a@2x.png", false, "@\"a@2x.png\"", 0),
            ("(old)", false, "@\"(old)\"", 0),
            ("(old)/a", false, "@\"(old)/a\"", 0),
            ("say \"hi\".md", false, "@'say \"hi\".md'", 0),
        ] {
            let expected = (written.to_owned(), back);
            assert_eq!(mention(path, is_folder), expected);
        }
        assert!(can_be_named("it's.md") && !can_be_named("\"it's\".md"));
        assert!(!can_be_named("a\nb"));
    }
}
