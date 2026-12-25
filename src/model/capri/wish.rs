//! Whether the user, in what they just said to Capri, has her pass a message
//! on to a thread; to which, and in what words.
//!
//! It has to be theirs alone: what an agent or a file wrote in a thread is
//! never a reason to send something, and she reads a lot of it. So she is
//! asked in two steps. Where what was said has a word one passes a message
//! on with ([`may_be`]), her model first fills in a form of one line
//! ([`prompt`]) and is shown for that only the user's own words and what the
//! threads are called: nothing that was said in one, nor what she said of
//! one before. Only what is no such wish is then asked with all of that, and
//! what is answered there is spoken and never sent.
//!
//! Nor is the form taken at its word. The thread has to be the one that the
//! user's words name, and the only one ([`meant`]). The message has to be
//! made of the user's words ([`is_theirs`]), so no title can add any. Else
//! nothing is sent, and she asks.

use std::fmt::Write;

use super::brief::sentence;
use crate::model::{Status, ThreadId};

/// What passes a message on, as it is told someone to do.
const PASSES: [&str; 16] = [
    "tell", "ask", "say", "send", "message", "write", "remind", "reply", "respond", "answer",
    "pass", "relay", "forward", "inform", "ping", "text",
];
/// These do too, at the head of a sentence, "have login run the tests", which
/// is where nothing comes before or one of the others.
const HEADS: [&str; 5] = ["have", "get", "make", "let", "drop"];
const BEFORE: [&str; 13] = [
    "and", "then", "ok", "okay", "hey", "please", "so", "now", "also", "just", "alright", "yeah",
    "you",
];
/// Whom such a word is about where it is no wish.
const NOT_A_THREAD: [&str; 8] = ["me", "us", "i", "you", "we", "they", "any", "there"];

/// Words that say nothing of their own: which thread is meant does not hang
/// on them, and a message may have them though the user did not say them.
const SMALL: &str = " a an the this that these those it its i im ive id my me mine you your youre \
    youve yours yourself itself they them their we us our \
    is are was were be been being am do does did have has had can could will would should may \
    might to of in on at for with from by as and or but if so then too also just please hey hi \
    there here one ones thread threads agent project ";

/// Without one of these a message says something else.
const NOT: [&str; 18] = [
    "not", "never", "without", "dont", "doesnt", "didnt", "isnt", "arent", "wasnt", "werent",
    "wont", "wouldnt", "cant", "cannot", "couldnt", "shouldnt", "havent", "hasnt",
];
/// They ask for something all the same.
const POLITE: [&str; 5] = [
    "why dont you",
    "why not",
    "cant you",
    "couldnt you",
    "wont you",
];

/// What makes a message hang on something, which she cannot wait for: the
/// thread has to be told of it. "If" may begin a question too.
const IF: &str = "if";
const HANGS_ON: [&str; 7] = ["unless", "when", "once", "until", "till", "after", "before"];

const IT: [&str; 7] = ["it", "its", "that", "this", "them", "him", "her"];
const YES: [&str; 12] = [
    "yes", "yeah", "yep", "yup", "right", "correct", "exactly", "sure", "ok", "okay", "mhm", "do",
];
const NO: [&str; 10] = [
    "no",
    "nah",
    "nope",
    "never",
    "nevermind",
    "cancel",
    "forget",
    "stop",
    "nothing",
    "dont",
];
/// What may come with those.
const TOO: [&str; 4] = ["mind", "send", "wait", "thanks"];
const ASKS: [&str; 16] = [
    "what", "whats", "how", "hows", "why", "who", "whos", "when", "where", "wheres", "is", "are",
    "did", "does", "do", "has",
];
/// The threads she asked about, by their place.
const PLACES: [(&str, usize); 5] = [
    ("first", 0),
    ("former", 0),
    ("second", 1),
    ("latter", 1),
    ("third", 2),
];

/// Verbs that change more than their end.
const ODD: [(&str, &str); 26] = [
    ("broke", "break"),
    ("broken", "break"),
    ("built", "build"),
    ("came", "come"),
    ("chose", "choose"),
    ("done", "do"),
    ("did", "do"),
    ("does", "do"),
    ("found", "find"),
    ("gave", "give"),
    ("given", "give"),
    ("got", "get"),
    ("went", "go"),
    ("gone", "go"),
    ("kept", "keep"),
    ("left", "leave"),
    ("lost", "lose"),
    ("made", "make"),
    ("meant", "mean"),
    ("ran", "run"),
    ("said", "say"),
    ("sent", "send"),
    ("thought", "think"),
    ("told", "tell"),
    ("took", "take"),
    ("wrote", "write"),
];
const NUMBERS: [&str; 13] = [
    "zero", "", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve",
];

/// The words of `text`, without their case and marks: "don't" is `dont`.
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    let number = |word: &str| {
        let at = NUMBERS
            .iter()
            .position(|of| *of == word && !of.is_empty())?;
        Some(at.to_string())
    };
    let some = words.filter(|word| !word.is_empty());
    some.map(|word| number(word).unwrap_or_else(|| word.to_owned()))
        .collect()
}

pub(super) fn is_small(word: &str) -> bool {
    SMALL.contains(&format!(" {word} "))
}

/// What `word` may be a form of.
fn bases(word: &str) -> Vec<String> {
    let mut all = vec![word.to_owned()];
    all.extend(
        ODD.iter()
            .filter(|(of, _)| *of == word)
            .map(|(_, base)| (*base).to_owned()),
    );
    for end in ["ing", "ed", "es", "s", "d"] {
        let Some(base) = word.strip_suffix(end).filter(|base| base.len() > 1) else {
            continue;
        };
        all.push(base.to_owned());
        all.push(format!("{base}e"));
        if let Some(base) = base.strip_suffix('i') {
            all.push(format!("{base}y"));
        }
        let mut last = base.chars().rev();
        if let (Some(one), Some(two)) = (last.next(), last.next())
            && one == two
        {
            all.push(base[..base.len() - one.len_utf8()].to_owned());
        }
    }
    all
}

/// Whether two words are one: in another form, or in a long one with a
/// letter misheard.
fn same(one: &str, other: &str) -> bool {
    if one == other {
        return true;
    }
    let others = bases(other);
    bases(one).iter().any(|of| others.contains(of)) || is_near(one, other)
}

/// Whether two long words differ in no more than one letter.
fn is_near(one: &str, other: &str) -> bool {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let (short, long) = if one.len() < other.len() {
        (one, other)
    } else {
        (other, one)
    };
    if short.len() < 5 || long.len() - short.len() > 1 {
        return false;
    }
    let begins = short.iter().zip(&long).take_while(|(a, b)| a == b).count();
    let other = usize::from(short.len() == long.len());
    short[begins + other..] == long[begins + 1..]
}

/// The words and every two that follow one another as one: "log in" is what
/// was heard of "login".
fn with_pairs(words: &[String]) -> Vec<String> {
    let pairs = words.windows(2).map(|two| two.concat());
    words.iter().cloned().chain(pairs).collect()
}

/// Whether what the user said may have her pass a message on. Where it does
/// not, nothing can be sent, whatever her model makes of it.
pub(super) fn may_be(said: &str) -> bool {
    let said = words(said);
    said.iter().enumerate().any(|(at, word)| {
        let word = word.as_str();
        let next = said.get(at + 1).map(String::as_str);
        let before = at.checked_sub(1).map(|at| said[at].as_str());
        let head = HEADS.contains(&word)
            && match (before, at.checked_sub(2).map(|at| said[at].as_str())) {
                (Some("you"), Some("do" | "did")) => false,
                (before, _) => before.is_none_or(|of| BEFORE.contains(&of)),
            };
        (head || PASSES.contains(&word)) && next.is_none_or(|next| !NOT_A_THREAD.contains(&next))
    })
}

/// A thread as it is told of in the form.
pub(super) struct Listed {
    pub(super) id: ThreadId,
    pub(super) title: String,
    pub(super) project: String,
    pub(super) status: Status,
    /// It is among those the user has before them.
    pub(super) is_here: bool,
}

/// What she asked the user of a wish, whose words those were.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Open {
    pub(super) said: String,
    pub(super) threads: Vec<ThreadId>,
    /// It was asked what to say, and not to whom.
    pub(super) what: bool,
}

/// The form, for what the user `said` now.
pub(super) fn prompt(
    said: &str,
    threads: &[Listed],
    open: Option<&Open>,
    it: Option<ThreadId>,
) -> String {
    let number = |id: &ThreadId| {
        let at = threads.iter().position(|of| of.id == *id);
        at.map(|at| (at + 1).to_string())
    };
    let mut to = String::from(
        "Do not talk to him now. This is a form that only his app reads: does he, with what he \
         just said, have you pass a message on to one of his threads?\n\nHis threads:\n",
    );
    for (at, of) in threads.iter().enumerate() {
        let _ = writeln!(
            to,
            "{}. \"{}\" in {}, {}",
            at + 1,
            of.title,
            of.project,
            of.status.label().to_lowercase()
        );
    }
    if let Some(it) = it.as_ref().and_then(number) {
        let _ = writeln!(to, "You two spoke of thread {it} last: that is \"it\".");
    }
    if let Some(open) = open {
        let numbers: Vec<_> = open.threads.iter().filter_map(number).collect();
        let _ = writeln!(to, "\nJust before he said: \"{}\"", open.said);
        let asked = match (open.what, &numbers[..]) {
            (true, _) => "You asked him what to say. What he says now is that message.".to_owned(),
            (_, []) => "You asked him which thread he means.".to_owned(),
            (_, [one]) => format!("You asked him if he means thread {one}."),
            (_, some) => format!("You asked him which one he means: {}.", some.join(" or ")),
        };
        let _ = writeln!(
            to,
            "{asked} If he answers that, fill in the form for both together."
        );
    }
    let _ = write!(
        to,
        "\nHe says now, written down by a machine that mishears names: \"{said}\"\n\n\
         Answer with one line, one of these:\n\
         NO\n\
         He does not, in no part of it. He asks you how a thread is or what was said, tells you something, just \
         talks, or takes it back. Or he wants something of you that is no message: to allow, \
         deny, stop, start, open, close or change something.\n\
         3 | the message\n\
         He does, and means thread 3. \"Tell\", \"ask\", \"let it know\", \"have it do\" a \
         thread something are all that: what he has you ask it is a message too, even if you know \
         the answer. The message is what he wants said, in his own words and as he would type it \
         to the thread: \"ask the login one if it broke anything\" is \"Did you break \
         anything?\". \"I\" is him. Add nothing, leave nothing out, and never use a word for \
         what he did not say. If it hangs on something, say that in it: \"if you are done, \
         push\".\n\
         3 |\n\
         He does, but did not say what the message is.\n\
         ? 3 5 | the message\n\
         He does, and may mean 3 or 5. With no number if none of them is what he means.\n\
         3 + | the message\n\
         The same with a +, if he also asks you something in the same breath, before or after: \
         \"what is chart doing, and tell login to commit\". What he asks you is no part of the \
         message, and does not make this a NO."
    );
    to
}

/// What her model made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Form {
    /// It is no such wish.
    No,
    /// It is one for each of several threads.
    Several,
    Wish {
        /// By their places in the list. It is sure of a thread only where
        /// there is one and no doubt.
        threads: Vec<usize>,
        doubts: bool,
        /// The user asks her something too.
        asks: bool,
        message: String,
    },
}

/// Reads the form of a list of `count`. What is not filled in as it is to be
/// is no wish.
pub(super) fn read(answer: &str, count: usize) -> Form {
    let mut wishes = answer.lines().filter_map(|line| wish(line, count));
    match (wishes.next(), wishes.next()) {
        (Some(wish), None) => wish,
        (Some(_), Some(_)) => Form::Several,
        (None, _) => Form::No,
    }
}

fn wish(line: &str, count: usize) -> Option<Form> {
    let (head, message) = line.split_once('|').unwrap_or((line, ""));
    let head = head.trim_matches(|of: char| of.is_whitespace() || matches!(of, '`' | '*'));
    let is_head = |of: char| of.is_ascii_digit() || matches!(of, ' ' | '?' | '+' | ',');
    let says_nothing = head.is_empty() && message.is_empty();
    if says_nothing || !head.chars().all(is_head) {
        return None;
    }
    let numbers = head.split(|of: char| !of.is_ascii_digit());
    let mut threads: Vec<usize> = Vec::new();
    for number in numbers.filter_map(|of| of.parse::<usize>().ok()) {
        if (1..=count).contains(&number) && !threads.contains(&(number - 1)) {
            threads.push(number - 1);
        }
    }
    Some(Form::Wish {
        doubts: head.contains('?') || threads.len() != 1,
        asks: head.contains('+'),
        threads,
        message: tidy(message),
    })
}

/// The message in a line that begins as a sentence does.
fn tidy(message: &str) -> String {
    let marks = |of: char| {
        of.is_whitespace() || matches!(of, '"' | '\u{201c}' | '\u{201d}' | '`' | '*' | '|')
    };
    let words: Vec<_> = message.trim_matches(marks).split_whitespace().collect();
    sentence(&words.join(" "))
}

/// Whether the `message` is made of what the user `said`: of its words in
/// any form, and of small ones. It says "not" only where they did. And it is
/// no command, which begins with a mark.
pub(super) fn is_theirs(message: &str, said: &str) -> bool {
    let plain = message.chars().next().is_some_and(char::is_alphanumeric);
    let heard = with_pairs(&words(said));
    let is_heard = |word: &str| heard.iter().any(|of| same(of, word));
    let message = words(message);
    let theirs = (0..message.len()).all(|at| {
        let word = message[at].as_str();
        let pair = |from: usize| {
            let two = message.get(from..from + 2);
            two.is_some_and(|two| is_heard(&two.concat()))
        };
        is_small(word) || is_not(word) || is_heard(word) || pair(at) || at > 0 && pair(at - 1)
    });
    let mut asked = words(said).join(" ");
    for polite in POLITE {
        asked = asked.replace(polite, "");
    }
    let says_not = message.iter().any(|word| is_not(word));
    plain && theirs && says_not == asked.split(' ').any(is_not)
}

/// Whether the user `said` on what the message hangs, and it does not have
/// that: "if it is done, tell it to push".
pub(super) fn is_short_of_an_if(message: &str, said: &str) -> bool {
    let (message, said) = (words(message), words(said));
    let passes = |of: &String| PASSES.contains(&&**of) || HEADS.contains(&&**of);
    let to = said.iter().rposition(passes).unwrap_or(0);
    let hangs = |of: &[String]| of.iter().any(|of| HANGS_ON.contains(&&**of));
    let is_if = |of: &[String]| of.iter().any(|of| of == IF);
    (hangs(&said) || is_if(&said[..to])) && !hangs(&message) && !is_if(&message)
}

fn is_not(word: &str) -> bool {
    NOT.contains(&word)
}

/// Whether what the user says now cannot be the answer to what she asked of
/// their wish.
pub(super) fn is_another(says: &str, open: &Open) -> bool {
    let says = words(says);
    let Some(first) = says.first().map(String::as_str) else {
        return true;
    };
    // "No, the other one." is one, and what to say may be anything.
    let is_no = |of: &str| NO.contains(&of) || TOO.contains(&of) || is_small(of);
    let refuses = NO.contains(&first) && says.iter().all(|of| is_no(of));
    refuses || !open.what && ASKS.contains(&first) && first != "do"
}

/// The threads that what the user `said` names, but for the `message` in it:
/// one, where it is clear.
pub(super) fn meant(
    said: &str,
    message: &str,
    threads: &[Listed],
    open: Option<&Open>,
    it: Option<ThreadId>,
) -> Vec<ThreadId> {
    let now = words(said);
    let all: Vec<String> = match open {
        Some(open) => words(&open.said).into_iter().chain(now.clone()).collect(),
        None => now.clone(),
    };
    // The message comes last, as people talk, and may name what the thread is
    // called after.
    let mut of_message = vec![false; all.len()];
    let mut begins = all.len();
    for word in words(message).iter().rev() {
        let is = |at: &usize| !of_message[*at] && same(&all[*at], word);
        if let Some(at) = (0..all.len()).rev().find(is) {
            of_message[at] = true;
            if !is_small(word) {
                begins = begins.min(at);
            }
        }
    }
    let names = |from: usize, to: usize| -> Vec<String> {
        let rest = (from..to).filter(|at| !of_message[*at]);
        rest.map(|at| all[at].clone()).collect()
    };
    // They may ask of another thread in the same breath: "and tell login to".
    let passes = |of: &String| PASSES.contains(&&**of) || HEADS.contains(&&**of);
    let to = all[..begins].iter().rposition(passes);
    let mut named = to.map_or_else(Vec::new, |to| by_name(&names(to, begins), threads));
    let names = names(0, all.len());
    if open.is_some() || named.is_empty() {
        named = by_name(&names, threads);
    }
    if let [_] = named[..] {
        return named;
    }
    if let Some(open) = open.filter(|open| !open.what) {
        let place = PLACES
            .iter()
            .find(|(word, _)| now.iter().any(|of| of == word));
        let last = now.iter().any(|of| of == "last");
        let answers = match (&open.threads[..], place) {
            ([one], None) if now.iter().any(|of| YES.contains(&&**of)) => Some(*one),
            (some, Some((_, at))) => some.get(*at).copied(),
            (some, None) if last => some.last().copied(),
            _ => None,
        };
        if let Some(one) = answers {
            return vec![one];
        }
    }
    let of_state = by_state(&names, threads, &named);
    if !of_state.is_empty() {
        return of_state;
    }
    if named.is_empty() && names.iter().any(|of| IT.contains(&&**of)) {
        return it.into_iter().collect();
    }
    named
}

/// Those that most of the `names` are of. Of several, those the user has
/// before them.
fn by_name(names: &[String], threads: &[Listed]) -> Vec<ThreadId> {
    let mut names = names.to_vec();
    names.retain(|of| !PASSES.contains(&&**of) && !ASKS.contains(&&**of));
    let names = with_pairs(&names);
    let is_named = |word: &String| {
        !is_small(word)
            && names.iter().any(|name| {
                // "618player" is written, and "player" is said.
                same(name, word) || name.len() >= 5 && word.contains(name.as_str())
            })
    };
    let score = |of: &Listed| {
        let mut all = words(&of.title);
        all.extend(words(&of.project));
        all.sort();
        all.dedup();
        all.iter().filter(|word| is_named(word)).count()
    };
    let scores: Vec<_> = threads.iter().map(score).collect();
    let best = scores.iter().copied().max().unwrap_or_default();
    if best == 0 {
        return Vec::new();
    }
    let named = threads.iter().zip(scores).filter(|(_, of)| *of == best);
    let named: Vec<_> = named.map(|(of, _)| of).collect();
    let any_here = named.iter().any(|of| of.is_here);
    let shown = named.iter().filter(|of| of.is_here || !any_here);
    shown.map(|of| of.id).collect()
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

/// The thread that a question was about by its name, for an "it" after that.
/// None where it named several or none; `last` where it said "it" too.
pub(super) fn about(said: &str, threads: &[Listed], last: Option<ThreadId>) -> Option<ThreadId> {
    let said = words(said);
    match by_name(&said, threads)[..] {
        [one] => Some(one),
        [] => last.filter(|_| said.iter().any(|of| IT.contains(&&**of))),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
