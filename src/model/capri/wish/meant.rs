//! Which thread the user names. One that they only point at, with "it" or
//! "the last one", is none of these: her model may tell which it is, and they
//! are asked before anything goes there.

use super::words::{PASSES, is_small, passes_at, same, with_pairs, words};
use super::{ASKS, Listed, Open};
use crate::model::ThreadId;

/// The threads she named as she asked, by their place.
const PLACES: [(&str, usize); 5] = [
    ("first", 0),
    ("former", 0),
    ("second", 1),
    ("latter", 1),
    ("third", 2),
];
/// Whoever is named with one of these is not the one, or not alone.
const NOT_ALONE: [&str; 24] = [
    "except",
    "but",
    "besides",
    "excluding",
    "apart",
    "other",
    "others",
    "than",
    "everyone",
    "everybody",
    "everything",
    "anyone",
    "anybody",
    "anything",
    "all",
    "both",
    "each",
    "every",
    "any",
    "or",
    "not",
    "isnt",
    "arent",
    "rather",
];
/// Titles have these, and so has what is said of any thread.
const COMMON: [&str; 22] = [
    "test", "tests", "fix", "build", "bug", "error", "page", "app", "code", "file", "run", "make",
    "add", "write", "new", "change", "update", "move", "release", "main", "agent", "work",
];

/// A title may have these too, and any thread be meant by them: "the new one"
/// is the last that was begun, and none that adds a new button.
const ANY: [&str; 24] = [
    "new", "newest", "old", "oldest", "last", "latest", "first", "next", "current", "recent",
    "main", "big", "small", "good", "bad", "same", "failed", "broken", "running", "working",
    "done", "finished", "ready", "stuck",
];

/// The threads that what the user `said` names, but for the `message` in it:
/// one, where it is clear. None where it is said that a thread is not the one.
/// It may be the answer to which one of the `open` ones they mean.
pub(in crate::model::capri) fn named(
    said: &str,
    message: &str,
    threads: &[Listed],
    open: Option<&Open>,
) -> Vec<ThreadId> {
    let said = words(said);
    let (rest, begins) = without(&said, message);
    if let Some(open) = open.filter(|open| !open.what) {
        if is_not_alone(&rest) {
            return Vec::new();
        }
        let named = by_name(&rest, threads);
        let mut asked = named.iter().filter(|of| open.threads.contains(of));
        return match (asked.next(), asked.next()) {
            (Some(one), None) => vec![*one],
            _ => named,
        };
    }
    // They may ask of another thread in the same breath: "and tell login to".
    let to = passes_at(&said, begins);
    let mut names = to.map_or(rest, |to| said[to..begins].to_vec());
    // A message may have the words of the name too: "get the build one to run
    // the build again". The name is what comes before "to" then.
    let is_name = |of: &String| !is_small(of) && !matches!(&**of, "it" | "him" | "her");
    if let Some(to) = to
        && !names.iter().skip(1).any(is_name)
    {
        let rest = &said[to..];
        let ends = |of: &String| matches!(&**of, "to" | "that" | "if");
        if let Some(end) = rest.iter().position(ends) {
            names = rest[..end].to_vec();
        }
    }
    // "Tell login not to push."
    if to.is_some() {
        while names.last().is_some_and(|of| of == "to" || of == "not") {
            names.pop();
        }
    }
    if is_not_alone(&names) {
        return Vec::new();
    }
    by_name(&names, threads)
}

/// The one of those she named that the user's answer has by its place.
pub(in crate::model::capri) fn placed(said: &str, open: &Open) -> Option<ThreadId> {
    let said = words(said);
    let is_said = |word: &str| said.iter().any(|of| of == word);
    let place = PLACES.iter().find(|(word, _)| is_said(word));
    let at = match place {
        Some((_, at)) => *at,
        None => is_said("last").then(|| open.threads.len().checked_sub(1))??,
    };
    open.threads.get(at).copied().filter(|_| open.read_out)
}

/// Whether what the user `said` is a question that names a thread, and not
/// the one that she asked them what to tell.
pub(in crate::model::capri) fn asks_of_another(
    said: &str,
    threads: &[Listed],
    open: &Open,
) -> bool {
    let said = words(said);
    let asks = said.first().is_some_and(|of| ASKS.contains(&&**of));
    let named = by_name(&said, threads);
    asks && !named.is_empty() && !named.iter().any(|of| open.threads.contains(of))
}

/// The words of `said` that are not of the `message`, and where that begins.
/// It comes last, as people talk, and may name what the thread is called
/// after.
fn without(said: &[String], message: &str) -> (Vec<String>, usize) {
    let mut of_message = vec![false; said.len()];
    let mut begins = said.len();
    for word in words(message).iter().rev() {
        let is = |at: &usize| !of_message[*at] && same(&said[*at], word);
        if let Some(at) = (0..said.len()).rev().find(is) {
            of_message[at] = true;
            if !is_small(word) {
                begins = begins.min(at);
            }
        }
    }
    let rest = said.iter().zip(&of_message).filter(|(_, of)| !**of);
    (rest.map(|(word, _)| word.clone()).collect(), begins)
}

fn is_not_alone(names: &[String]) -> bool {
    names.iter().any(|of| NOT_ALONE.contains(&&**of))
}

fn words_of(of: &Listed) -> Vec<String> {
    let mut all = words(&of.title);
    all.extend(words(&of.project));
    all.retain(|word| !is_small(word));
    all
}

/// "618player" is written, and "player" is said.
fn names_it(name: &str, word: &str) -> bool {
    same(name, word) || name.len() >= 5 && word.contains(name)
}

/// Those that most of the `names` are of, of those the user has before them
/// where there are any; and any other that one of the names is of alone.
fn by_name(names: &[String], threads: &[Listed]) -> Vec<ThreadId> {
    let says = |of: &String| {
        !is_small(of)
            && !ANY.contains(&&**of)
            && !PASSES.contains(&&**of)
            && !ASKS.contains(&&**of)
            && of.len() > 1
    };
    let mut names = with_pairs(names);
    names.retain(says);
    let hits = |of: &Listed| -> Vec<usize> {
        let all = words_of(of);
        let is_hit = |at: &usize| all.iter().any(|word| names_it(&names[*at], word));
        (0..names.len()).filter(is_hit).collect()
    };
    let score = |of: &Listed| {
        let mut all = words_of(of);
        all.sort();
        all.dedup();
        let is_named = |word: &&String| names.iter().any(|name| names_it(name, word));
        all.iter().filter(is_named).count()
    };
    let scores: Vec<_> = threads.iter().map(|of| (of, score(of))).collect();
    let best = scores.iter().map(|(_, score)| *score).max();
    let Some(best) = best.filter(|best| *best > 0) else {
        return Vec::new();
    };
    let named: Vec<_> = scores.iter().filter(|(_, of)| *of == best).collect();
    let any_here = named.iter().any(|(of, _)| of.is_here);
    let shown = named.into_iter().filter(|(of, _)| of.is_here || !any_here);
    let mut named: Vec<_> = shown.map(|(of, _)| *of).collect();
    if let [one] = named[..] {
        let own = hits(one);
        let is_other = |of: &&Listed| {
            of.id != one.id && of.is_here && hits(of).iter().any(|hit| !own.contains(hit))
        };
        named.extend(threads.iter().filter(is_other));
    }
    named.into_iter().map(|of| of.id).collect()
}

/// Whether the `word` is one of the title that not every title has.
pub(in crate::model::capri) fn is_word_of(word: &str, title: &str) -> bool {
    tells_apart(word)
        && words(title)
            .iter()
            .any(|of| tells_apart(of) && same(of, word))
}

fn tells_apart(word: &str) -> bool {
    let is_common = || COMMON.iter().any(|common| same(common, word));
    word.len() > 3 && !is_small(word) && !ASKS.contains(&word) && !is_common()
}

/// How many of those the title has.
pub(in crate::model::capri) fn says_of(title: &str) -> usize {
    words(title).iter().filter(|word| tells_apart(word)).count()
}

/// Whether the `word` is one of the project's name.
pub(in crate::model::capri) fn is_name(project: &str, word: &str) -> bool {
    let mut names = words(project).into_iter();
    names.any(|name| !is_small(&name) && names_it(word, &name))
}

/// Whether `line` speaks of the thread: by its project, or by a word of its
/// title.
pub(in crate::model::capri) fn speaks_of(line: &str, title: &str, project: &str) -> bool {
    let line = with_pairs(&words(line));
    let title: Vec<_> = words(title)
        .into_iter()
        .filter(|of| tells_apart(of))
        .collect();
    let is_in = |word: &String| title.iter().any(|of| same(of, word));
    let project = words(project);
    let is_of = |word: &String| {
        let mut names = project.iter().filter(|of| !is_small(of));
        names.any(|name| names_it(word, name))
    };
    line.iter().any(|word| is_in(word) || is_of(word))
}
