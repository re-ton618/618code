//! Finding what the user looks for in what was said: the words as they are
//! typed, next to one another, in capitals or not. Where they are is told in
//! bytes of the text.

use std::ops::Range;

use crate::model::hints::ranking;

/// What the user looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words {
    /// As they were typed, with one space between two.
    typed: String,
    folded: String,
}

/// What is between two texts of one message that are shown apart, as a
/// question and its answer are: no words are found over it.
pub(crate) const BORDER: char = '\u{1e}';

/// `text` as words are compared with it. What is at a place in it is at the
/// same place in the text.
pub(crate) fn fold(text: &str) -> String {
    ranking::fold(text)
}

impl Words {
    /// None where nothing is typed.
    pub(crate) fn of(typed: &str) -> Option<Self> {
        let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
        (!typed.is_empty()).then(|| Self {
            folded: fold(&typed),
            typed,
        })
    }

    /// Whether they are enough to look through every conversation for: one
    /// letter of an alphabet is in all of them.
    pub(crate) fn are_enough(&self) -> bool {
        self.typed.len() > 1
    }

    /// Whether these, which [`Self::fit`] told of, are all of them.
    pub(crate) fn are_all(&self, words: &str) -> bool {
        self.typed == words
    }

    /// Whether `text` is these words and nothing more.
    fn are(&self, text: &str) -> bool {
        self.next(&fold(text), 0) == Some(0..text.len())
    }

    /// Everywhere they are in a text, which is `folded`.
    pub(crate) fn all(&self, folded: &str) -> impl Iterator<Item = Range<usize>> {
        let mut from = 0;
        std::iter::from_fn(move || {
            let found = self.next(folded, from)?;
            from = found.end;
            Some(found)
        })
    }

    /// The first place from `from` on where they follow one another. Between
    /// two of them is any white space: lines end, and are set in, where nobody
    /// would type it.
    fn next(&self, folded: &str, mut from: usize) -> Option<Range<usize>> {
        let (first, rest) = self.folded.split_once(' ').unwrap_or((&self.folded, ""));
        loop {
            let start = from + folded[from..].find(first)?;
            let mut words = rest.split(' ').filter(|word| !word.is_empty());
            let end = words.try_fold(start + first.len(), |end, word| {
                let after = &folded[end..];
                let next = after.trim_start();
                let follows = next.len() < after.len() && next.starts_with(word);
                follows.then(|| end + after.len() - next.len() + word.len())
            });
            if let Some(end) = end {
                return Some(start..end);
            }
            from = start + first.chars().next().map_or(1, char::len_utf8);
        }
    }

    /// Where the first of them is in a message, which is `folded`, and what it
    /// is: all of them or, where the message has each of them somewhere, the
    /// longest one.
    pub(crate) fn fit(&self, folded: &str) -> Option<(Range<usize>, &str)> {
        if let Some(found) = self.next(folded, 0) {
            return Some((found, &self.typed));
        }
        let mut words = self.folded.split(' ');
        if !words.all(|word| folded.contains(word)) {
            return None;
        }
        // The words of both are as long, but for no letter.
        let pairs = self.folded.split(' ').zip(self.typed.split(' '));
        let (longest, typed) = pairs.max_by_key(|(word, _)| word.len())?;
        let at = folded.find(longest)?;
        Some((at..at + longest.len(), typed))
    }
}

/// Where words were found in a text, and which of those places the user went
/// to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Marks {
    /// In their order, none within another.
    pub(crate) ranges: Vec<Range<usize>>,
    pub(crate) now: Option<usize>,
    /// What was found there; none without any.
    pub(crate) words: Option<Words>,
}

/// A piece of a text that has marks: within one, or between two.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Piece<'a> {
    pub(crate) text: &'a str,
    pub(crate) mark: Option<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    /// It is the one the user went to.
    pub(crate) now: bool,
    /// That one begins with this piece.
    pub(crate) here: bool,
}

impl Marks {
    pub(crate) fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Those of them that are right in `text`: it may have changed since they
    /// were found in it, and then the words are elsewhere, or no longer there.
    pub(crate) fn right_in(&self, text: &str) -> Self {
        let mut right = Self {
            words: self.words.clone(),
            ..Self::default()
        };
        for (number, range) in self.ranges.iter().enumerate() {
            let is = text.get(range.clone());
            let words = self.words.as_ref();
            if is.zip(words).is_some_and(|(is, words)| words.are(is)) {
                if self.now == Some(number) {
                    right.now = Some(right.ranges.len());
                }
                right.ranges.push(range.clone());
            }
        }
        right
    }

    /// Whether there is any in the `length` bytes from `at` on.
    pub(crate) fn within(&self, at: usize, length: usize) -> bool {
        let next = self.ranges.partition_point(|range| range.end <= at);
        let next = self.ranges.get(next);
        next.is_some_and(|range| range.start < at + length)
    }

    /// `text`, which begins at `at`, in its pieces; none of them is empty.
    pub(crate) fn cut<'a>(&self, at: usize, text: &'a str) -> Vec<Piece<'a>> {
        let mut pieces = Vec::new();
        let mut from = 0;
        let mut push = |range: Range<usize>, mark| {
            if !range.is_empty() {
                let text = &text[range];
                pieces.push(Piece { text, mark });
            }
        };
        let first = self.ranges.partition_point(|range| range.end <= at);
        for (number, range) in self.ranges.iter().enumerate().skip(first) {
            if range.start >= at + text.len() {
                break;
            }
            let start = range.start.max(at) - at;
            let end = (range.end - at).min(text.len());
            push(from..start, None);
            let now = self.now == Some(number);
            let here = now && range.start >= at;
            push(start..end, Some(Mark { now, here }));
            from = end;
        }
        push(from..text.len(), None);
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From where to where the words are in the text.
    fn found(words: &str, text: &str) -> Vec<(usize, usize)> {
        let folded = fold(text);
        let words = Words::of(words).unwrap();
        words.all(&folded).map(|at| (at.start, at.end)).collect()
    }

    #[test]
    fn words_are_found_in_capitals_or_not_and_over_the_end_of_a_line() {
        assert_eq!(found("the FILE", "The file. the\nfile"), [(0, 8), (10, 18)]);
        assert_eq!(found("  the   file ", "the file"), [(0, 8)]);
        // Any white space is as good as one space, and has the length it has.
        assert_eq!(found("a = 1; b", "if a  = 1;\n    b"), [(3, 16)]);
        assert_eq!(found("aa b", "aaa b"), [(1, 5)]);
        assert!(found("a b", "ab a").is_empty());
        // A letter whose small one is longer leaves the places as they are.
        assert_eq!(
            found("ÉTÉ", "İ un été"),
            [("İ un ".len(), "İ un été".len())]
        );
        assert!(found("nothing", "of it").is_empty());
        assert_eq!(Words::of("  "), None);
    }

    #[test]
    fn a_message_fits_words_next_to_one_another_and_then_apart() {
        let words = Words::of("Redis session").unwrap();
        let fit = |text: &str| {
            let folded = fold(text);
            words.fit(&folded).map(|(at, what)| (at, what.to_owned()))
        };
        assert_eq!(
            fit("a redis session"),
            Some((2..15, "Redis session".into()))
        );
        assert_eq!(fit("Sessions in Redis"), Some((0..7, "session".into())));
        assert_eq!(fit("Redis alone"), None);
    }

    #[test]
    fn marks_of_a_text_that_changed_are_only_where_the_words_still_are() {
        let words = Words::of("the \u{e9}t\u{e9}").unwrap();
        let text = "In the \u{e9}t\u{e9}, or the \u{c9}t\u{e9}.";
        let marks = Marks {
            ranges: words.all(&fold(text)).collect(),
            now: Some(1),
            words: Some(words),
        };
        assert_eq!(marks.right_in(text), marks);
        assert_eq!(marks.right_in(&format!("{text} And on")), marks);
        // The first is still there, and the other past the end.
        let cut = marks.right_in("In the \u{e9}t\u{e9}, or the \u{c9}");
        assert_eq!((cut.ranges, cut.now), (marks.ranges[..1].to_vec(), None));
        let one = marks.right_in("It: the \u{e9}t\u{e9}, the \u{c9}t\u{e9}.");
        assert_eq!((one.ranges, one.now), (Vec::new(), None));
        // Each begins and ends within a letter.
        for moved in [
            "\u{1f3d6}\u{1f3d6}\u{1f3d6}\u{1f3d6}\u{1f3d6}\u{1f3d6}\u{1f3d6}",
            "",
        ] {
            assert!(marks.right_in(moved).is_empty());
        }
    }

    #[test]
    fn a_mark_is_cut_where_the_text_is() {
        let marks = Marks {
            ranges: vec![2..6, 8..9],
            now: Some(0),
            words: None,
        };
        let cut = |at, text| {
            let pieces = marks.cut(at, text).into_iter();
            let pieces = pieces.map(|piece| {
                let mark = piece.mark.map_or("", |mark| match (mark.now, mark.here) {
                    (true, true) => "!",
                    (true, false) => "+",
                    _ => "*",
                });
                format!("{mark}{}", piece.text)
            });
            pieces.collect::<Vec<_>>()
        };
        assert_eq!(cut(0, "abcd"), ["ab", "!cd"]);
        assert_eq!(cut(4, "efghij"), ["+ef", "gh", "*i", "j"]);
        assert_eq!(cut(9, "jk"), ["jk"]);
        assert!(!marks.within(6, 2) && marks.within(6, 3));
    }
}
