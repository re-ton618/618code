//! The words of what the user said, and whether a message is made of them.

use super::sentence_ends;

/// What passes a message on, as it is told someone to do.
pub(super) const PASSES: [&str; 16] = [
    "tell", "ask", "say", "send", "message", "write", "remind", "reply", "respond", "answer",
    "pass", "relay", "forward", "inform", "ping", "text",
];
/// These do too, at the head of a clause: "have login run the tests".
pub(super) const HEADS: [&str; 5] = ["have", "get", "make", "let", "drop"];

/// Words that say nothing of their own: which thread is meant does not hang
/// on them, and a message may have them though the user did not say them.
const SMALL: &str = " a an the this that these those it its i im ive id my me mine you your youre \
    youve yours yourself itself they them their we us our \
    is are was were be been being am do does did have has had can could will would should may \
    might to of in on at for with from by as and or but so then too also just please hey hi \
    there here one ones thread threads agent project ";

/// How often one of these is said is not to change.
const NOT: [&str; 17] = [
    "not", "never", "dont", "doesnt", "didnt", "isnt", "arent", "wasnt", "werent", "wont",
    "wouldnt", "cant", "cannot", "couldnt", "shouldnt", "havent", "hasnt",
];
/// Nor is one of these to be left out, nor a number.
const KEPT: [&str; 6] = ["only", "except", "without", "instead", "apart", "besides"];
/// What a message hangs on, which she cannot wait for: the thread has to be
/// told of it.
const IF: &str = "if";
const HANGS_ON: [&str; 8] = [
    "unless", "when", "once", "until", "till", "after", "before", "provided",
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
/// "One" is another word too.
const NUMBERS: [&str; 20] = [
    "zero",
    "",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// The words of `text`, without their case and marks: "don't" is `dont`, and
/// "twenty five" is `25`.
pub(super) fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let all = text.split(|letter: char| !letter.is_alphanumeric());
    let mut words: Vec<String> = Vec::new();
    let mut tens = None;
    for word in all.filter(|word| !word.is_empty()) {
        let small = NUMBERS.iter().position(|of| *of == word);
        let ten = TENS.iter().position(|of| *of == word);
        let number = match (small, ten) {
            (Some(number @ 1..=9), _) if tens.is_some() => {
                words.pop();
                Some(tens.unwrap_or_default() + number)
            }
            (Some(number), _) => Some(number),
            (_, Some(at)) => Some((at + 2) * 10),
            _ => None,
        };
        tens = number.filter(|_| ten.is_some());
        words.push(number.map_or_else(|| word.to_owned(), |number| number.to_string()));
    }
    words
}

pub(in crate::model::capri) fn is_small(word: &str) -> bool {
    SMALL.contains(&format!(" {word} "))
}

fn is_number(word: &str) -> bool {
    word.contains(|letter: char| letter.is_ascii_digit())
}

/// What `word` may be a form of.
fn bases(word: &str) -> Vec<String> {
    let mut all = vec![word.to_owned()];
    let odd = ODD.iter().filter(|(of, _)| *of == word);
    all.extend(odd.map(|(_, base)| (*base).to_owned()));
    for end in ["ing", "ion", "ed", "es", "s", "d"] {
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
/// letter misheard. A number is that number.
pub(in crate::model::capri) fn same(one: &str, other: &str) -> bool {
    if one == other {
        return true;
    }
    if is_number(one) || is_number(other) {
        return false;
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
pub(super) fn with_pairs(words: &[String]) -> Vec<String> {
    let pairs = words.windows(2).map(|two| two.concat());
    words.iter().cloned().chain(pairs).collect()
}

/// Whether the word at this place is a thing here, and nothing to do: "send it
/// a message", "any reply from login".
pub(super) fn is_thing(words: &[String], at: usize) -> bool {
    let may_be = matches!(
        &*words[at],
        "message" | "reply" | "answer" | "text" | "ping" | "say"
    );
    let before = at.checked_sub(1).map(|at| &*words[at]);
    let of_it = [
        "a", "an", "the", "my", "your", "his", "her", "its", "this", "that", "another", "any",
        "no", "what", "whats", "which", "last", "first", "next", "new",
    ];
    let is_from = words.get(at + 1).is_some_and(|of| of == "from");
    may_be && (is_from || before.is_some_and(|of| of_it.contains(&of)))
}

/// Where the last word of `said` before `end` is that passes something on.
pub(super) fn passes_at(said: &[String], end: usize) -> Option<usize> {
    let passes = |at: &usize| {
        let word = &*said[*at];
        !is_thing(said, *at) && (PASSES.contains(&word) || HEADS.contains(&word))
    };
    (0..end).rev().find(passes)
}

fn is_not(word: &str) -> bool {
    NOT.contains(&word)
}

fn hangs(word: &str) -> bool {
    word == IF || HANGS_ON.contains(&word)
}

/// Where each word of `message` that says something is in `said`, in the same
/// order; none where one is not. A part of it that begins with a condition may
/// come before the rest or after it. A word of the thread's `title` may be
/// where that is named: "get the checkout test to run twice".
fn places(message: &[String], said: &[String], title: &[String]) -> Option<Vec<usize>> {
    let find = |at: usize, from: usize, to: usize| -> Option<(usize, usize)> {
        let two = message.get(at..at + 2).map(<[String]>::concat);
        (from..to).find_map(|place| {
            let here = |word: &str| {
                let pair = || said.get(place..place + 2).map(<[String]>::concat);
                same(&said[place], word) || pair().is_some_and(|pair| same(&pair, word))
            };
            let is_pair = || two.as_deref().is_some_and(|two| same(&said[place], two));
            if here(&message[at]) {
                Some((place, 1))
            } else {
                is_pair().then_some((place, 2))
            }
        })
    };
    let turns = message.iter().any(|word| hangs(word));
    let mut places: Vec<usize> = Vec::new();
    let (mut from, mut to) = (0, said.len());
    let mut at = 0;
    while at < message.len() {
        let word = &message[at];
        if is_small(word) || is_not(word) {
            at += 1;
            continue;
        }
        let first = places.first().copied();
        let is_name = |first| title.contains(word) && find(at, 0, first).is_some();
        if find(at, from, to).is_none() && first.is_some_and(is_name) {
            at += 1;
            continue;
        }
        let found = find(at, from, to).or_else(|| {
            // Once.
            let first = first.filter(|_| turns && to == said.len())?;
            to = first;
            find(at, 0, first)
        })?;
        places.push(found.0);
        from = found.0 + 1;
        at += found.1;
    }
    Some(places)
}

/// The part of what was `said` that is about the message, whose words are at
/// `places`: from what passes it on, and without what the user asks after it.
fn about_it<'a>(text: &str, said: &'a [String], places: &[usize]) -> &'a [String] {
    let first = places.iter().copied().min().unwrap_or(said.len());
    let last = places.iter().copied().max().unwrap_or_default();
    let from = passes_at(said, first).map_or(0, |at| at + 1);
    let to = if text.trim_end().ends_with('?') {
        let ends = sentence_ends(text, true);
        ends.into_iter().find(|end| *end > last)
    } else {
        None
    };
    &said[from..to.unwrap_or(said.len()).max(from)]
}

/// Whether the `message` is made of what the user `said`: of its words in any
/// form and in their order, and of small ones. What changes a message is not
/// left out: that it is only for some, or not, or how many. And it is no
/// command, which begins with a mark.
pub(in crate::model::capri) fn is_theirs(message: &str, text: &str, title: &str) -> bool {
    let plain = message.chars().next().is_some_and(char::is_alphanumeric);
    let (message, said) = (words(message), words(text));
    let places = places(&message, &said, &words(title));
    let Some(places) = places.filter(|_| plain) else {
        return false;
    };
    let first = places.iter().copied().min().unwrap_or(said.len());
    let refused = passes_at(&said, first)
        .and_then(|at| at.checked_sub(1))
        .is_some_and(|before| is_not(&said[before]));
    let part = about_it(text, &said, &places);
    let count = |of: &[String]| of.iter().filter(|word| is_not(word)).count();
    let kept = part.iter().enumerate().all(|(at, word)| {
        // "Twelve, no, sixteen", or "no, wait" takes back what came before it.
        let takes_back = ["wait", "sorry", "actually", "never", "hold", "hang", "no"];
        let next = part.get(at + 1);
        let is_back = next.is_some_and(|of| takes_back.contains(&&**of));
        let is_no = || {
            let of_numbers = at > 0 && is_number(&part[at - 1]);
            let says_so = |of: &String| {
                !is_small(of) && !PASSES.contains(&&**of) && !(of_numbers && is_number(of))
            };
            word == "no" && !is_back && next.is_some_and(says_so)
        };
        let stays = KEPT.contains(&&**word) || is_number(word) && !is_back || is_no();
        !stays || message.contains(word)
    });
    !refused && kept && count(part) == count(&message)
}

/// Whether the user's `answer` to which thread they mean has something that
/// changes the message too, and is not in it: "login, and only the form". The
/// thread may be called after such a word.
pub(in crate::model::capri) fn has_more(message: &str, answer: &str, title: &str) -> bool {
    let (message, title) = (words(message), words(title));
    let changes =
        |word: &String| KEPT.contains(&&**word) || hangs(word) || is_not(word) || is_number(word);
    let mut answer = words(answer).into_iter().filter(changes);
    answer.any(|word| !message.contains(&word) && !title.contains(&word))
}

/// Whether the user `said` on what the message hangs, and it does not have
/// that: "if it is done, tell it to push".
pub(in crate::model::capri) fn is_short_of_an_if(message: &str, text: &str) -> bool {
    let (message, said) = (words(message), words(text));
    let places = places(&message, &said, &[]).unwrap_or_default();
    let first = places.iter().copied().min().unwrap_or(said.len());
    let to = passes_at(&said, first).unwrap_or_default();
    // "Ask it if it is done" asks, and hangs on nothing.
    let part = about_it(text, &said, &places);
    let asks = said.get(to).is_some_and(|of| of == "ask") || part.iter().any(|of| of == "know");
    let hangs_on = |of: &String| hangs(of) && !(of == IF && asks);
    let is_said = part.iter().any(hangs_on) || said[..to].iter().any(|of| hangs(of));
    is_said && !message.iter().any(|of| hangs(of))
}
