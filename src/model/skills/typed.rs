//! What the user types for a server: a command taken apart, and shown again
//! so that nothing in it is unseen, neither a character nor that something
//! else will be put in its place.

use unicode_width::UnicodeWidthChar;

/// Whether a backslash has the next character stand for itself. On Windows it is
/// what the folders of a path are parted by.
const ESCAPES: bool = !cfg!(windows);

/// The words of a command as a shell would take them, but that nothing in
/// them is replaced; none where a quote is not closed.
pub(crate) fn words(typed: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = typed.chars();
    while let Some(char) = chars.next() {
        match char {
            ' ' | '\t' | '\n' | '\r' => words.extend(word.take()),
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        end if end == char => break,
                        '\\' if ESCAPES && char == '"' => {
                            let next = chars.next()?;
                            if !matches!(next, '"' | '\\' | '$' | '`') {
                                word.push('\\');
                            }
                            word.push(next);
                        }
                        other => word.push(other),
                    }
                }
            }
            '\\' if ESCAPES => word.get_or_insert_default().push(chars.next()?),
            other => word.get_or_insert_default().push(other),
        }
    }
    words.extend(word);
    Some(words)
}

/// `words` as they could be typed: those with a space in them in quotes, and
/// what cannot be seen told as its number.
pub(crate) fn typed(words: &[impl AsRef<str>]) -> String {
    let word = |word: &str| {
        let plain = |char: char| {
            !is_unseen(char)
                && (char.is_alphanumeric()
                    || !char.is_ascii()
                    || "_-./:=@%+,~".contains(char)
                    || !ESCAPES && char == '\\')
        };
        if !word.is_empty() && word.chars().all(plain) {
            word.to_owned()
        } else if is_filled_in(word) {
            // A shell would put something in its place too in these.
            if !ESCAPES {
                return format!("\"{}\"", seen(&word.replace('"', "\"'\"'\"")));
            }
            let escaped = word.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{}\"", seen(&escaped.replace('`', "\\`")))
        } else {
            let quote = if ESCAPES { "'\\''" } else { "'\"'\"'" };
            format!("'{}'", seen(&word.replace('\'', quote)))
        }
    };
    let words: Vec<_> = words.iter().map(|of| word(of.as_ref())).collect();
    words.join(" ")
}

/// `text` with the number of each character in it that cannot be seen or
/// looks like a space and is none.
pub(crate) fn seen(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    for char in text.chars() {
        if is_unseen(char) {
            seen.extend(char.escape_unicode());
        } else {
            seen.push(char);
        }
    }
    seen
}

fn is_unseen(char: char) -> bool {
    // Those of some width that are empty all the same: the soft hyphen, the
    // fillers of Hangul and the blank of Braille.
    let empty = matches!(
        char,
        '\u{ad}' | '\u{115f}' | '\u{3164}' | '\u{ffa0}' | '\u{2800}'
    );
    let wide = char.width().unwrap_or(0) > 0;
    empty || !wide || (char != ' ' && char.is_whitespace())
}

/// Whether OMP puts something else in the place of a part of it.
pub(crate) fn is_filled_in(text: &str) -> bool {
    text.contains("${")
}
