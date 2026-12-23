//! What the caret is in: a command, what may follow one, or the name of a
//! file; and how a file is written so that the agent reads it.
//!
//! OMP takes a file for one after an `@` at the start or after a space, up to
//! the next space or in quotes. Brackets, quotes and stops around it are not
//! of it, so a path that has any at its ends is in quotes too.

use std::ops::Range;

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
    /// Where it is in the text, in bytes: up to the caret, and past the
    /// quote that ends it there.
    pub(crate) range: Range<usize>,
    /// What was typed of it, without its mark.
    pub(crate) query: String,
}

impl Token {
    fn new(of: Of, range: Range<usize>, query: &str) -> Self {
        Self {
            of,
            range,
            query: query.to_owned(),
        }
    }
}

/// What the caret is in, `caret` UTF-16 units into the text.
pub(super) fn at(text: &str, caret: u32) -> Option<Token> {
    let caret = byte_at(text, caret);
    let before = &text[..caret];
    let command = before.strip_prefix('/');
    if let Some(name) = command
        && !name.contains(char::is_whitespace)
    {
        // Another slash makes it a path.
        return (!name.contains('/')).then(|| Token::new(Of::Command, 0..caret, name));
    }
    if let Some(file) = file(text, caret) {
        return Some(file);
    }
    let line = command.filter(|line| !line.contains('\n'))?;
    let (name, after) = line.split_once(char::is_whitespace)?;
    let word = after.trim_start();
    if name.is_empty() || word.contains(char::is_whitespace) {
        return None;
    }
    let of = Of::Choice(name.to_owned().into());
    Some(Token::new(of, caret - word.len()..caret, word))
}

fn file(text: &str, caret: usize) -> Option<Token> {
    let before = &text[..caret];
    let token = |start: usize, end: usize, query: &str| {
        let query = query.strip_prefix("./").unwrap_or(query);
        Token::new(Of::File, start..end, query)
    };
    let word = before.trim_end_matches(|c: char| !c.is_whitespace()).len();
    if let Some(path) = before[word..].strip_prefix('@')
        && !path.starts_with(QUOTES)
    {
        return Some(token(word, caret, path));
    }
    QUOTES.into_iter().find_map(|quote| {
        let start = before.rfind(&format!("@{quote}"))?;
        let path = &before[start + 2..];
        let begins = before[..start]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !begins || path.contains([quote, '\n']) {
            return None;
        }
        let end = caret + usize::from(text[caret..].starts_with(quote));
        Some(token(start, end, path))
    })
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

/// Where the UTF-16 unit `at` is, in bytes: the letter's start where it is
/// in the middle of one.
fn byte_at(text: &str, at: u32) -> usize {
    let mut units = 0;
    for (byte, letter) in text.char_indices() {
        units += letter.len_utf16() as u32;
        if units > at {
            return byte;
        }
    }
    text.len()
}

/// Where the byte `at` is, in UTF-16 units.
pub(super) fn unit_at(text: &str, at: usize) -> u32 {
    text[..at].encode_utf16().count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The token in a text at its `|`, as what it is of, itself and what is
    /// typed of it.
    fn token(text: &str) -> Option<(Of, String, String)> {
        let at = text.find('|').expect("a caret");
        let text = text.replacen('|', "", 1);
        let token = super::at(&text, unit_at(&text, at))?;
        Some((token.of, text[token.range].to_owned(), token.query))
    }

    fn of(of: Of, itself: &str, query: &str) -> Option<(Of, String, String)> {
        Some((of, itself.to_owned(), query.to_owned()))
    }

    #[test]
    fn a_file_begins_a_word_and_goes_to_the_caret() {
        for (text, itself, query) in [
            ("@|", "@", ""),
            ("see @src/ma|in.rs", "@src/ma", "src/ma"),
            ("a\n@b|", "@b", "b"),
            ("@./a|", "@./a", "a"),
            ("@node/@types|", "@node/@types", "node/@types"),
            ("see @\"my notes/a b|", "@\"my notes/a b", "my notes/a b"),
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
    }

    #[test]
    fn a_command_begins_the_message_and_a_choice_follows_it() {
        let choice = |name: &'static str| Of::Choice(name.into());
        assert_eq!(token("/|"), of(Of::Command, "/", ""));
        assert_eq!(token("/ef|fort"), of(Of::Command, "/ef", "ef"));
        assert_eq!(token("/effort |"), of(choice("effort"), "", ""));
        assert_eq!(token("/effort  hi|"), of(choice("effort"), "hi", "hi"));
        assert_eq!(token("/review @a|"), of(Of::File, "@a", "a"));
        for text in [
            " /a|", "so /a|", "/usr/b|", "/ a|", "|/a", "/a b c|", "/a\n|",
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
