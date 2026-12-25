//! Which thread the user means by what they said.

use super::words::{PASSES, is_small, passes_at, same, with_pairs, words};
use super::{ASKS, Listed, NO, Open, may_be};
use crate::model::{Status, ThreadId};

const YES: [&str; 12] = [
    "yes", "yeah", "yep", "yup", "right", "correct", "exactly", "sure", "ok", "okay", "mhm", "do",
];
/// The threads she asked about, by their place.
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
/// Whom one of these is told, the thread they spoke of is told.
const TOLD: [&str; 10] = [
    "tell", "ask", "have", "get", "make", "let", "remind", "message", "ping", "inform",
];
const IT: [&str; 3] = ["it", "him", "her"];
/// What a question about a thread has beside its name.
const OF_A_THREAD: [&str; 15] = [
    "up", "going", "doing", "done", "finished", "ready", "working", "running", "failed", "stuck",
    "now", "still", "yet", "today", "far",
];
/// Titles have these, and so has what is said of any thread.
const COMMON: [&str; 22] = [
    "test", "tests", "fix", "build", "bug", "error", "page", "app", "code", "file", "run", "make",
    "add", "write", "new", "change", "update", "move", "release", "main", "agent", "work",
];

/// The threads that what the user `said` names, but for the `message` in it:
/// one, where it is clear. None too where it is said that a thread is not the
/// one.
pub(in crate::model::capri) fn meant(
    said: &str,
    message: &str,
    threads: &[Listed],
    open: Option<&Open>,
    it: Option<ThreadId>,
) -> Vec<ThreadId> {
    let Some(open) = open else {
        return named(&words(said), message, threads, it);
    };
    let now = words(said);
    if open.what {
        // Or it is a wish of its own.
        let own = if may_be(said) {
            named(&now, message, threads, it)
        } else {
            Vec::new()
        };
        return match own[..] {
            [_] => own,
            _ => open.threads.clone(),
        };
    }
    // The answer names it, or says which of those she named.
    let (rest, _) = without(&now, message);
    if !is_not_alone(&rest) {
        let own = by_name(&rest, threads);
        let asked: Vec<_> = own.iter().filter(|of| open.threads.contains(of)).collect();
        if let [&one] = asked[..] {
            return vec![one];
        }
        if let [_] = own[..] {
            return own;
        }
    }
    let place = PLACES
        .iter()
        .find(|(word, _)| now.iter().any(|of| of == word));
    let is_said = |all: &[&str]| now.iter().any(|of| all.contains(&&**of));
    let answers = match (&open.threads[..], place) {
        ([one], None) if is_said(&YES) && !is_said(&NO) => Some(*one),
        (some, Some((_, at))) => some.get(*at).copied(),
        (some, None) if is_said(&["last"]) => some.last().copied(),
        _ => None,
    };
    if let Some(one) = answers {
        return vec![one];
    }
    let both: Vec<_> = words(&open.said).into_iter().chain(now).collect();
    named(&both, message, threads, it)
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

fn named(
    said: &[String],
    message: &str,
    threads: &[Listed],
    it: Option<ThreadId>,
) -> Vec<ThreadId> {
    let (rest, begins) = without(said, message);
    // They may ask of another thread in the same breath: "and tell login to".
    let to = passes_at(said, begins);
    let mut names = to.map_or(rest, |to| said[to..begins].to_vec());
    // A message may have the words of the name too: "get the build one to run
    // the build again". The name is what comes before "to" then.
    let is_name = |of: &&String| !is_small(of) && !IT.contains(&&***of);
    if let Some(to) = to
        && !names.iter().skip(1).any(|of| is_name(&of))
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
    let named = by_name(&names, threads);
    if let [_] = named[..] {
        return named;
    }
    let of_state = by_state(&names, threads, &named);
    if !of_state.is_empty() {
        return of_state;
    }
    if named.is_empty() && is_told_it(&names) {
        // "Is redis stuck? Tell it to go on."
        let before = &said[..to.unwrap_or_default()];
        let it = match by_name(before, threads)[..] {
            [] => it,
            _ => thread_of(before, threads, None),
        };
        return it.into_iter().collect();
    }
    named
}

fn is_not_alone(names: &[String]) -> bool {
    names.iter().any(|of| NOT_ALONE.contains(&&**of))
}

/// Whether "it" comes right behind what passes something on: "that" may be
/// any other thing.
fn is_told_it(names: &[String]) -> bool {
    let [told, whom, rest @ ..] = names else {
        return false;
    };
    let one = matches!(&**whom, "that" | "this") && rest.first().is_some_and(|of| of == "one");
    TOLD.contains(&&**told) && (IT.contains(&&**whom) || one)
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
        !is_small(of) && !PASSES.contains(&&**of) && !ASKS.contains(&&**of) && of.len() > 1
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

/// The ones of `among`, or of all, that are as the user says: "the one that
/// failed".
fn by_state(names: &[String], threads: &[Listed], among: &[ThreadId]) -> Vec<ThreadId> {
    let has = |words: &[&str]| names.iter().any(|of| words.contains(&&**of));
    let pick = |is: fn(Status) -> bool| -> Vec<ThreadId> {
        let of = threads.iter().filter(|of| {
            is(of.status) && of.is_here && (among.is_empty() || among.contains(&of.id))
        });
        of.map(|of| of.id).collect()
    };
    if has(&["failed", "broken", "crashed"]) {
        return pick(Status::failed);
    }
    if has(&["running", "working", "busy"]) {
        return pick(|of| of == Status::Running);
    }
    if has(&["finished", "done", "ready"]) {
        let news = pick(|of| of == Status::Done);
        return if news.is_empty() {
            pick(|of| of == Status::Idle)
        } else {
            news
        };
    }
    Vec::new()
}

/// The thread that is "it" after what the user `said`: the one that asks for
/// by its name, or `last` where it says "it" too. A question that only has a
/// word of a title in it may be about anything: then there is none.
pub(in crate::model::capri) fn about(
    said: &str,
    threads: &[Listed],
    last: Option<ThreadId>,
) -> Option<ThreadId> {
    thread_of(&words(said), threads, last)
}

fn thread_of(said: &[String], threads: &[Listed], last: Option<ThreadId>) -> Option<ThreadId> {
    match by_name(said, threads)[..] {
        [one] => {
            let of = threads.iter().find(|of| of.id == one)?;
            let all = words_of(of);
            let is_named = |word: &String| all.iter().any(|of| names_it(word, of));
            let says = |word: &&String| {
                !is_small(word) && !ASKS.contains(&&***word) && !OF_A_THREAD.contains(&&***word)
            };
            let alone = said.iter().filter(says).all(is_named);
            let pointed = said.windows(2).any(|two| {
                is_named(&two[0]) && matches!(&*two[1], "one" | "thread" | "agent" | "project")
            });
            (alone || pointed).then_some(one)
        }
        [] => last.filter(|_| said.iter().any(|of| matches!(&**of, "it" | "its"))),
        _ => None,
    }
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
