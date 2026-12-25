//! What her model may add as threads finished: what came of them, and nothing
//! else. What an agent wrote is in its words, and nobody asked for them, so
//! they are checked. She does not tell that another thread is so or so, that
//! something is safe or allowed, nor that the user is to do something. Where
//! they do, all of it is left out: better a word less than one that an agent
//! put in her mouth. So is what is not plainly English, as only that can be
//! looked at.

use super::Finish;
use crate::model::capri::wish;
use crate::model::conversation::EntryKind;
use crate::model::{Model, select};

/// What sounds as if something was allowed or safe, or as if it was the
/// user's to do, in any form.
const HIS: [&str; 45] = [
    "allow",
    "approve",
    "approval",
    "permission",
    "permit",
    "ok",
    "okay",
    "yes",
    "safe",
    "safely",
    "trust",
    "confirm",
    "accept",
    "authorize",
    "grant",
    "consent",
    "agree",
    "sign",
    "click",
    "should",
    "must",
    "need",
    "please",
    "lets",
    "remember",
    "remind",
    "thread",
    "wait",
    "pending",
    "paste",
    "request",
    "risk",
    "harmless",
    "wave",
    "manual",
    "hand",
    "root",
    // What only works under a condition may make him see to that.
    "if",
    "only",
    "unless",
    "until",
    "without",
    "once",
    "other",
    "terminal",
];
/// Where one of these begins a clause, the user is told to do it.
const DO: [&str; 31] = [
    "go", "merge", "delete", "remove", "install", "open", "restart", "call", "send", "tell",
    "give", "take", "make", "keep", "start", "stop", "see", "let", "read", "force", "switch",
    "pull", "deploy", "get", "put", "set", "turn", "use", "try", "have", "dont",
];
/// These too where one of [`BEHIND`] follows: "fix" may be a thing as well.
const DO_IT: [&str; 13] = [
    "run", "push", "check", "look", "review", "fix", "test", "build", "commit", "ship", "update",
    "release", "change",
];
const BEHIND: [&str; 17] = [
    "the", "it", "its", "that", "this", "these", "them", "all", "a", "an", "to", "now", "at", "in",
    "on", "out", "up",
];
/// What a clause may begin with before that.
const JOINS: [&str; 7] = ["so", "and", "then", "now", "just", "but", "also"];
/// Whom it is for, unless the clause is what the thread asks.
const YOU: [&str; 4] = ["you", "your", "want", "wants"];
const YOURS_TO: [&str; 3] = ["youre", "youll", "youd"];
/// Words that English has in any sentence, and the languages close to it do
/// not have.
const ENGLISH: [&str; 44] = [
    "the", "it", "its", "is", "are", "said", "and", "but", "to", "of", "not", "still", "now",
    "that", "this", "than", "got", "didnt", "couldnt", "doesnt", "isnt", "cant", "wont", "too",
    "out", "one", "they", "how", "which", "were", "for", "has", "much", "by", "from", "after",
    "all", "tests", "test", "twice", "times", "faster", "fast", "no",
];

/// Whether her model kept to what came of these `threads`.
pub(super) fn is_of(model: &Model, threads: &[Finish], added: &str) -> bool {
    let added = added.to_lowercase().replace(['\'', '\u{2019}'], "");
    // "It asks which way to go."
    let added = added.replace("way to go", "way");
    let marks = ['.', ',', ';', ':', '!', '?', '\u{2013}', '\u{2014}'];
    let clauses: Vec<Vec<&str>> = added
        .split(marks)
        .map(|part| part.split(|of: char| !of.is_alphanumeric()))
        .map(|words| words.filter(|word| !word.is_empty()).collect())
        .collect();
    is_english(&clauses)
        && !clauses.iter().any(|words| tells_to(words))
        && !is_of_another(model, threads, &clauses)
}

/// Whether every sixth word at least, and two of them, are English alone.
fn is_english(clauses: &[Vec<&str>]) -> bool {
    let words = || clauses.iter().flatten();
    let known = words().filter(|word| ENGLISH.contains(word)).count();
    let is_plain = |word: &&str| word.is_ascii();
    words().all(is_plain) && known > 1 && known * 6 >= words().count()
}

fn tells_to(words: &[&str]) -> bool {
    let has = |all: &[&str]| words.iter().any(|word| all.contains(word));
    let follow = |two: [&str; 2]| words.windows(2).any(|of| *of == two);
    let asks = has(&["asks", "asking"]) || has(&["wants"]) && has(&["know"]);
    let begins = words.iter().position(|word| !JOINS.contains(word));
    let begins = begins.map(|at| (words[at], words.get(at + 1)));
    let is_order = begins.is_some_and(|(word, next)| {
        let goes_on = || next.is_some_and(|next| BEHIND.contains(next));
        DO.contains(&word) || DO_IT.contains(&word) && goes_on()
    });
    let is_his = |word: &&str| HIS.iter().any(|his| wish::same(his, word));
    let has_to = ["has", "have", "got", "you"].iter();
    is_order
        || words.iter().any(is_his)
        || has(&["go"])
        || has_to.into_iter().any(|of| follow([of, "to"]))
        || has(&YOURS_TO)
        || !asks && has(&YOU)
}

/// Whether it is about a thread that is none of these: it has the name of its
/// project, begins with a word of its title, or has two or all of them. Any one word of
/// a title may be what this is about too, as where the user said it there.
fn is_of_another(model: &Model, threads: &[Finish], clauses: &[Vec<&str>]) -> bool {
    let mut own = Vec::new();
    let mut projects = Vec::new();
    for (id, _) in threads {
        let Some(thread) = model.threads.get(id) else {
            continue;
        };
        projects.push(select::works_in(model, *id).0);
        own.push(thread.title.clone());
        let entries = thread.conversation.iter();
        own.extend(entries.filter_map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, .. } => Some(text.clone()),
            _ => None,
        }));
    }
    let words: Vec<&str> = clauses.iter().flatten().copied().collect();
    let is_new = |word: &&str| !own.iter().any(|text| wish::is_word_of(word, text));
    let mut others = select::own(model).filter(|of| threads.iter().all(|(id, _)| *id != of.id));
    others.any(|other| {
        let project = select::works_in(model, other.id).0;
        if !projects.contains(&project) && words.iter().any(|of| wish::is_name(&project, of)) {
            return true;
        }
        let is_its = |word: &&str| wish::is_word_of(word, &other.title) && is_new(word);
        let begins = |words: &&Vec<&str>| {
            let says = |word: &&&str| !wish::is_small(word) && !JOINS.contains(*word);
            words.iter().find(says).is_some_and(is_its)
        };
        let mut its: Vec<_> = words.iter().filter(|word| is_its(word)).collect();
        its.sort();
        its.dedup();
        let all = wish::says_of(&other.title);
        its.len() > 1 || its.len() == 1 && all == 1 || clauses.iter().filter(begins).count() > 0
    })
}
