//! How well a name fits what is typed of it. Both are compared as [`fold`]
//! has them.

use std::ops::Range;

/// The least a name fits, with letters between those that were typed: this
/// many times as long as they are.
const LOOSEST: usize = 4;

/// How a name fits, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum How {
    Exact,
    Prefix,
    /// A word in it begins so.
    Word,
    Within,
    /// It has the letters in their order, from the start of a word on,
    /// over so many bytes.
    Letters(u32),
}

/// The text in small letters. What is at a place in it is at the same place
/// in the text: a letter whose small one is longer or shorter stays.
pub(crate) fn fold(text: &str) -> String {
    let small = |letter: char| {
        let mut small = letter.to_lowercase();
        match (small.next(), small.next()) {
            (Some(one), None) if one.len_utf8() == letter.len_utf8() => one,
            _ => letter,
        }
    };
    text.chars().map(small).collect()
}

/// How `text` fits the `query`, and from which byte on. `folded` is the text
/// as [`fold`] has it, as the query is.
pub(crate) fn fit(query: &str, text: &str, folded: &str) -> Option<(How, usize)> {
    if folded.starts_with(query) {
        let exact = folded.len() == query.len();
        return Some((if exact { How::Exact } else { How::Prefix }, 0));
    }
    let mut within = None;
    for (at, _) in folded.match_indices(query) {
        if starts_word(text, at) {
            return Some((How::Word, at));
        }
        within = within.or(Some((How::Within, at)));
    }
    within.or_else(|| letters(query, text, folded))
}

/// Which bytes of a name that fits are those typed.
pub(crate) fn marks(query: &str, folded: &str, (how, at): (How, usize)) -> Vec<Range<usize>> {
    let mut marks: Vec<Range<usize>> = Vec::new();
    if !matches!(how, How::Letters(_)) {
        marks.push(at..at + query.len());
        return marks;
    }
    walk(query, &folded[at..], |place, letter| {
        let (start, end) = (at + place, at + place + letter.len_utf8());
        match marks.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => marks.push(start..end),
        }
    });
    marks
}

fn letters(query: &str, text: &str, folded: &str) -> Option<(How, usize)> {
    let first = query.chars().next()?;
    let starts = folded.match_indices(first).map(|(at, _)| at);
    let spans = starts.filter(|&at| starts_word(text, at)).filter_map(|at| {
        let span = walk(query, &folded[at..], |_, _| {})?;
        (span <= LOOSEST * query.len()).then_some((How::Letters(span as u32), at))
    });
    spans.min()
}

/// Goes through the letters of the query in `folded`, each at the first
/// place after the one before; how far that is, if it has them all.
fn walk(query: &str, folded: &str, mut each: impl FnMut(usize, char)) -> Option<usize> {
    let mut end = 0;
    for letter in query.chars() {
        let at = end + folded[end..].find(letter)?;
        each(at, letter);
        end = at + letter.len_utf8();
    }
    Some(end)
}

fn starts_word(text: &str, at: usize) -> bool {
    let Some(before) = text[..at].chars().next_back() else {
        return true;
    };
    let capital = text[at..].starts_with(char::is_uppercase);
    !before.is_alphanumeric() || (capital && !before.is_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn how(query: &str, text: &str) -> Option<How> {
        let folded = fold(text);
        Some(fit(&fold(query), text, &folded)?.0)
    }

    #[test]
    fn a_name_fits_by_its_words_and_then_by_its_letters() {
        assert_eq!(how("main.rs", "Main.rs"), Some(How::Exact));
        assert_eq!(how("main", "main.rs"), Some(How::Prefix));
        for text in [
            "the_bar",
            "the-bar",
            "the.bar",
            "theBar",
            "skill:bar",
            "a/bar",
        ] {
            assert_eq!(how("bar", text), Some(How::Word), "{text}");
        }
        assert_eq!(how("bar", "crowbar"), Some(How::Within));
        // The word counts, though the letters come before it.
        assert_eq!(how("bar", "crowbar_bar"), Some(How::Word));
        assert_eq!(how("tkl", "tool_kit_list"), Some(How::Letters(10)));
        // From the start of a word on, and not from all over it.
        assert_eq!(how("ool", "tool_kit"), Some(How::Within));
        assert_eq!(how("okl", "tool_kit_list"), None);
        assert_eq!(how("ab", "a_long_way_to_b"), None);
        assert_eq!(how("\u{fc}ber", "\u{dc}bersicht.md"), Some(How::Prefix));
    }

    #[test]
    fn what_was_typed_is_marked_where_it_is() {
        let marked = |query: &str, text: &str| -> Vec<String> {
            let folded = fold(text);
            let fit = fit(query, text, &folded).unwrap();
            let marks = marks(query, &folded, fit).into_iter();
            marks.map(|mark| text[mark].to_owned()).collect()
        };
        assert_eq!(marked("b\u{e4}r", "die_B\u{c4}ren"), ["B\u{c4}r"]);
        assert_eq!(marked("coli", "\u{65e5}/COmposer_LIst"), ["CO", "LI"]);
        // Its small letter is longer: it stays as it is.
        assert_eq!(marked("b", "\u{130}/b"), ["b"]);
    }
}
