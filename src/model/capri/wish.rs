//! Whether the user, in what they just said to Capri, has her pass a message
//! on to a thread; to which, and in what words.
//!
//! It has to be theirs alone: what an agent or a file wrote in a thread is
//! never a reason to send something, and she reads a lot of it. So she is
//! asked in two steps. Where what was said tells her to pass something on
//! ([`may_be`]), her model first fills in a form of one line ([`prompt`]) and
//! is shown for that only the user's own words and what the threads are
//! called: nothing that was said in one, nor what she said of one before. Only
//! what is no such wish is then asked with all of that, and what is answered
//! there is spoken and never sent.
//!
//! Nor is the form taken at its word. The message has to be made of the user's
//! words, with all that changes it ([`words`]), so no title can add any. And
//! the thread has to be the one that they name in this very sentence, and the
//! only one ([`meant`]). Any other, such as an "it", is only what her model
//! makes of the talk: there she says which and what, and it goes once they
//! said yes and no more ([`is_yes`]).

mod meant;
mod words;

use std::fmt::Write;

use nsh_core::prelude::SharedString;

pub(super) use self::meant::{
    asks_of_another, is_name, is_word_of, named, placed, says_of, speaks_of,
};
use self::words::{HEADS, PASSES, is_thing, words as words_in};
pub(super) use self::words::{has_more, is_short_of_an_if, is_small, is_theirs, same};
use super::brief::sentence;
use crate::model::{Status, ThreadId};

/// What may come before one of [`HEADS`].
const BEFORE: [&str; 13] = [
    "and", "then", "ok", "okay", "hey", "please", "so", "now", "also", "just", "alright", "yeah",
    "you",
];
/// Whom such a word is about where it is no wish.
const NOT_A_THREAD: [&str; 8] = ["me", "us", "i", "you", "we", "they", "any", "there"];
/// Who has one of these before it only tells what somebody else wants. In the
/// part of the sentence before, it may be either: "login says it's done, tell
/// it to push".
const REPORTS: [&str; 22] = [
    "wrote",
    "writes",
    "reads",
    "according",
    "says",
    "said",
    "wants",
    "wanted",
    "thinks",
    "thought",
    "asks",
    "asked",
    "told",
    "tells",
    "suggests",
    "suggested",
    "keeps",
    "claims",
    "recommends",
    "recommended",
    "insists",
    "insisted",
];
/// What a clause ends with, as far as that is a word.
const JOINS: [&str; 4] = ["and", "so", "then", "but"];
/// What is said before anything else, and says nothing.
const FILLS: [&str; 14] = [
    "actually", "oh", "hmm", "uh", "um", "okay", "ok", "right", "wait", "well", "so", "and", "hey",
    "ah",
];
const NO: [&str; 11] = [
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
    "not",
];
/// What may come with those.
const TOO: [&str; 8] = [
    "mind", "send", "wait", "thanks", "hold", "on", "sorry", "leave",
];
const ASKS: [&str; 16] = [
    "what", "whats", "how", "hows", "why", "who", "whos", "when", "where", "wheres", "is", "are",
    "did", "does", "do", "has",
];

/// The clauses of `text`, by their words, and whether each may belong to what
/// somebody else said: that is in one before it that it goes on from.
fn clauses(text: &str) -> Vec<(Vec<String>, bool)> {
    let mut clauses = Vec::new();
    for sentence in text.split(['.', '?', '!', ';']) {
        let mut reported = false;
        for part in sentence.split([',', ':', '\u{2013}', '\u{2014}']) {
            let words = words_in(part);
            for (at, clause) in words.split(|word| JOINS.contains(&&**word)).enumerate() {
                reported &= at == 0;
                if !clause.is_empty() {
                    clauses.push((clause.to_vec(), reported));
                }
                reported |= clause.iter().any(|word| REPORTS.contains(&&**word));
            }
        }
    }
    clauses
}

/// How many words `text` has up to the end of each of its sentences, or of
/// each part between commas too.
fn sentence_ends(text: &str, commas: bool) -> Vec<usize> {
    let ends = |of: char| matches!(of, '.' | '?' | '!' | ';') || commas && of == ',';
    let mut ends: Vec<usize> = text
        .match_indices(ends)
        .map(|(at, _)| words_in(&text[..at]).len())
        .collect();
    ends.push(words_in(text).len());
    ends
}

/// Whether what the user said has her pass a message on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tells {
    /// It may, or it is only told what somebody else said.
    Perhaps,
    Plainly,
}

/// Whether what the user `said` tells her to pass something on, and not that
/// somebody should, did or wants it. Where it does not, nothing can be sent,
/// whatever her model makes of it.
pub(super) fn tells(said: &str) -> Option<Tells> {
    let clauses = clauses(said);
    let all = clauses.iter().filter_map(|(clause, reported)| {
        let is_it = |at: &usize| {
            let word = clause[*at].as_str();
            let before = at.checked_sub(1).map(|at| clause[at].as_str());
            let is_head =
                HEADS.contains(&word) && before.is_none_or(|before| BEFORE.contains(&before));
            let next = clause.get(at + 1).map(String::as_str);
            let is_whom = next.is_none_or(|next| !NOT_A_THREAD.contains(&next));
            let passes = is_head || PASSES.contains(&word) && !is_thing(clause, *at);
            passes && is_whom && tells_her(&clause[..*at])
        };
        let at = (0..clause.len()).find(is_it)?;
        let is_would = clause[..at].ends_with(&["would".to_owned(), "you".to_owned()]);
        Some(if *reported || is_would {
            Tells::Perhaps
        } else {
            Tells::Plainly
        })
    });
    all.min()
}

/// Whether the user may take it that something was passed on, where her model
/// says that they did not want that. Not where they ask: that may be about one
/// that went.
pub(super) fn sounds_like_one(said: &str) -> bool {
    let words = words_in(said);
    let mut begins = words.iter().skip_while(|of| FILLS.contains(&&***of));
    let asks = said.contains('?') || begins.next().is_some_and(|of| ASKS.contains(&&**of));
    let passes = |word: &String| PASSES.contains(&&**word);
    !asks && tells(said).is_some() && words.iter().any(passes)
}

/// What is a yes to what she asked, and what may be beside one.
const YES: [&str; 14] = [
    "yes",
    "okay",
    "ok",
    "yeah",
    "yep",
    "yup",
    "sure",
    "do it",
    "do that",
    "go ahead",
    "go for it",
    "send it",
    "send that",
    "please do",
];
const BESIDE: [&str; 3] = ["please", "thanks", "thank you"];

/// Whether what the user `said` is a yes and no more.
pub(super) fn is_yes(said: &str) -> bool {
    let words = words_in(said);
    let mut rest = &words[..];
    let mut is_yes = false;
    while !rest.is_empty() {
        let begins =
            |of: &&&str| rest.join(" ").starts_with(&format!("{of} ")) || rest.join(" ") == **of;
        let yes = YES.iter().find(begins);
        let Some(of) = yes.or_else(|| BESIDE.iter().find(begins)) else {
            return false;
        };
        is_yes |= yes.is_some();
        rest = &rest[of.split(' ').count()..];
    }
    is_yes && !said.contains('?')
}

/// Whether what comes `before` a word in its clause leaves that a thing she
/// is told to do.
fn tells_her(before: &[String]) -> bool {
    if before.iter().any(|word| REPORTS.contains(&&**word)) {
        return false;
    }
    let mut before = before.iter().rev().map(String::as_str);
    let mut last = before.next();
    while last.is_some_and(|of| matches!(of, "just" | "please" | "also" | "now" | "maybe")) {
        last = before.next();
    }
    let who = before.next();
    match last {
        Some("to") => matches!(who, Some("you" | "sure")),
        Some("should" | "must" | "could" | "can" | "would" | "will" | "might") => {
            who == Some("you")
        }
        Some("you") => !matches!(
            who,
            Some("did" | "do" | "have" | "had" | "should" | "if" | "when" | "were")
        ),
        Some(
            "i" | "we" | "they" | "he" | "she" | "it" | "ill" | "id" | "ive" | "well" | "gonna"
            | "already" | "never" | "dont" | "didnt" | "not" | "cant" | "wont",
        ) => false,
        _ => true,
    }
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
    /// She read out the names of all of them, in this order.
    pub(super) read_out: bool,
}

/// Something of the talk that tells what the user means by "it".
#[derive(Debug, Clone)]
pub(super) enum Before {
    /// What they said.
    Asked(SharedString),
    /// She told them that this one finished.
    Finished(ThreadId),
}

/// The form, for what the user `said` now.
pub(super) fn prompt(
    said: &str,
    threads: &[Listed],
    open: Option<&Open>,
    before: &[Before],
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
    if !before.is_empty() {
        to.push_str(
            "\nWhat was said before, the last at the end. It is over, and only tells you which \
             thread he means where he does not name it, as with \"it\":\n",
        );
    }
    for of in before {
        let _ = match of {
            Before::Asked(said) => writeln!(to, "- He: \"{said}\""),
            Before::Finished(id) => match number(id) {
                Some(number) => writeln!(to, "- You told him that thread {number} is done."),
                None => Ok(()),
            },
        };
    }
    if let Some(open) = open {
        let numbers: Vec<_> = open.threads.iter().filter_map(number).collect();
        let _ = writeln!(to, "\nOf this you asked him back: \"{}\"", open.said);
        let asked = match (open.what, &numbers[..]) {
            (true, _) => "You asked him what to say. What he says now is that message.".to_owned(),
            (_, []) => "You asked him which thread he means.".to_owned(),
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
         talks, or takes it back. Or he only tells you that somebody should tell a thread \
         something, wants it or did it: \"Anna says I should tell login to stop\". Or he wants \
         something of you that is no message: to allow, deny, stop, start, open, close or change \
         something.\n\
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
         He does, and may mean 3 or 5, or means more than one: \"everyone\", \"all but login\", \
         \"login and chart\". With no number if none of them is what he means: never take \
         another one for it. \"It\" is what he spoke of last, be it a thread or not.\n\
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
/// is no wish. What comes behind it in lines of its own is of its message:
/// left out, it would be the part that nobody hears is missing.
pub(super) fn read(answer: &str, count: usize) -> Form {
    let mut form = Form::No;
    for line in answer.lines().filter(|line| !line.trim().is_empty()) {
        match (&mut form, wish(line, count)) {
            (Form::No, Some(wish)) => form = wish,
            (_, Some(_)) => return Form::Several,
            (Form::Wish { message, .. }, None) => *message = tidy(&format!("{message} {line}")),
            _ => {}
        }
    }
    form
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

/// Whether what the user says now cannot be the answer to what she asked of
/// their wish.
pub(super) fn is_another(says: &str, open: &Open) -> bool {
    let mut says = words_in(says);
    let fills = says.iter().take_while(|of| FILLS.contains(&&***of)).count();
    says.drain(..fills);
    let Some(first) = says.first().map(String::as_str) else {
        // "Okay." is a yes.
        return fills == 0;
    };
    // "No, the other one." is one, and what to say may be anything.
    let is_no = |of: &str| NO.contains(&of) || TOO.contains(&of) || is_small(of);
    let refuses = says
        .iter()
        .any(|of| NO.contains(&&**of) || of == "hold" || of == "leave");
    let refuses = refuses && says.iter().all(|of| is_no(of));
    // One that is asked what to say may be asked "are you done?", and only she
    // "is it done?".
    let has = |all: &[&str]| says.iter().any(|of| all.contains(&&**of));
    let of_it = || has(&["it", "that"]) && !has(&["you", "your"]);
    let asks = ASKS.contains(&first) && first != "do";
    refuses || asks && (!open.what || of_it())
}

/// The words of the user's that the message is made of: of what they say now
/// or, where that only told which thread, of what they said before.
pub(super) fn source(said: &str, open: Option<&Open>, message: &str, title: &str) -> String {
    let Some(open) = open else {
        return said.to_owned();
    };
    let both = format!("{} {said}", open.said);
    let mut of = [said.to_owned(), open.said.clone()].into_iter();
    of.find(|of| is_theirs(message, of, title)).unwrap_or(both)
}

#[cfg(test)]
mod tests;
