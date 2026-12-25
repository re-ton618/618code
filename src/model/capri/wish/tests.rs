use super::*;

const LOGIN: ThreadId = ThreadId(1);
const PAGE: ThreadId = ThreadId(2);
const REDIS: ThreadId = ThreadId(3);
const OPUS: ThreadId = ThreadId(4);
const GONE: ThreadId = ThreadId(5);

fn list() -> Vec<Listed> {
    let of = |id, title: &str, project: &str, status, is_here| Listed {
        id,
        title: title.to_owned(),
        project: project.to_owned(),
        status,
        is_here,
    };
    let failed = Status::Failed { seen: true };
    vec![
        of(LOGIN, "Fix login", "harbor", Status::Running, true),
        of(
            PAGE,
            "Animate the login page",
            "lattice",
            Status::Done,
            true,
        ),
        of(REDIS, "Move sessions to Redis", "harbor", failed, true),
        of(
            OPUS,
            "How is Opus gapless?",
            "618player",
            Status::Idle,
            true,
        ),
        of(GONE, "Old lattice colors", "lattice", Status::Idle, false),
    ]
}

fn open(said: &str, threads: &[ThreadId]) -> Open {
    Open {
        said: said.to_owned(),
        threads: threads.to_vec(),
        what: false,
        read_out: true,
    }
}

#[test]
fn only_words_that_pass_something_on_may_be_a_wish() {
    for said in [
        "Tell the login one to commit.",
        "okay, and can you ask Redis if it broke anything",
        "Let harbor know that I like it.",
        "Have the login one run the tests.",
        "Can you have harbor push?",
        "What's up with opus? And get harbor to push.",
        "Tell me what's up, then tell login to go on.",
    ] {
        assert!(tells(said) == Some(Tells::Plainly), "{said}");
    }
    for said in [
        "What's up?",
        "Tell me about login.",
        "What does harbor want?",
        "Let me know what login does.",
        "Did login push?",
        "Do I have anything to do?",
        "Do you have anything on login?",
        "Allow it.",
        "Have they finished?",
        "",
    ] {
        assert!(tells(said).is_none(), "{said}");
    }
}

#[test]
fn the_form_is_one_line_and_anything_else_is_no_wish() {
    let wish = |threads: &[usize], doubts, asks, message: &str| Form::Wish {
        threads: threads.to_vec(),
        doubts,
        asks,
        message: message.to_owned(),
    };
    for (answer, form) in [
        ("NO", Form::No),
        ("", Form::No),
        ("Sure, I told the login one | run it", Form::No),
        (
            "3 | run the  tests",
            wish(&[2], false, false, "Run the tests"),
        ),
        ("`3 | \"Run it.\"`", wish(&[2], false, false, "Run it.")),
        ("3 + | Run it.", wish(&[2], false, true, "Run it.")),
        ("? 1 2 | Run it.", wish(&[0, 1], true, false, "Run it.")),
        ("? | Run it.", wish(&[], true, false, "Run it.")),
        ("| Run it.", wish(&[], true, false, "Run it.")),
        ("3 |", wish(&[2], false, false, "")),
        ("3", wish(&[2], false, false, "")),
        // There is no such thread.
        ("9 | Run it.", wish(&[], true, false, "Run it.")),
        ("1 | Run it.\n2 | Run it.", Form::Several),
    ] {
        assert_eq!(read(answer, 5), form, "{answer}");
    }
}

#[test]
fn a_message_has_no_word_that_the_user_did_not_say() {
    for (message, said) in [
        ("Run the tests again", "tell login to run the tests again"),
        (
            "Did you break anything?",
            "ask the redis one if it broke anything",
        ),
        ("Are you using Redis?", "ask login if it uses redis"),
        (
            "I don't want it in bold",
            "tell login I don't want it in bold",
        ),
        ("Don't push", "tell login not to push"),
        (
            "Check out the login page",
            "tell harbor to checkout the log in page",
        ),
        ("Fix the 2 tests", "tell login to fix the two tests"),
        ("Push", "why don't you tell harbor to push"),
    ] {
        assert!(is_theirs(message, said, ""), "{message}");
    }
    for (message, said) in [
        ("Run the tests and push", "tell login to run the tests"),
        ("Delete everything", "what's up with login"),
        ("Commit", "tell login not to commit"),
        ("Don't commit", "tell login to commit"),
        ("Commit", "don't tell login to commit"),
        // Neither a command nor a file.
        ("/new", "tell login new"),
        ("!push", "tell login to push"),
        ("@push", "tell login to push"),
        ("", "tell login"),
    ] {
        assert!(!is_theirs(message, said, ""), "{message}");
    }
}

#[test]
fn a_message_that_hangs_on_something_says_so() {
    for (message, said, short) in [
        ("Push", "if login is done tell it to push", true),
        (
            "If you are done push",
            "if login is done tell it to push",
            false,
        ),
        ("Push", "tell login to push once it's done", true),
        (
            "Push once you're done",
            "tell login to push once it's done",
            false,
        ),
        (
            "Did you break anything?",
            "ask login if it broke anything",
            false,
        ),
        ("Push", "tell login to push", false),
    ] {
        assert_eq!(is_short_of_an_if(message, said), short, "{said}");
    }
}

#[test]
fn a_thread_is_meant_where_what_was_said_names_it_and_no_other() {
    let threads = list();
    let meant = |said: &str, message: &str| super::named(said, message, &threads, None);
    // Both are about the login.
    assert_eq!(meant("Tell the login one to push", "Push"), [LOGIN, PAGE]);
    assert_eq!(meant("Tell the harbor login to push", "Push"), [LOGIN]);
    assert_eq!(meant("Tell the log in page to push", "Push"), [PAGE]);
    assert_eq!(
        meant("Tell the login one that's running to push", "Push"),
        [LOGIN, PAGE]
    );
    assert_eq!(meant("Tell harbor to push", "Push"), [LOGIN, REDIS]);
    // One that is out of the way is not in the way either.
    assert_eq!(meant("Tell lattice to push", "Push"), [PAGE]);
    assert_eq!(meant("Tell the old colors one to push", "Push"), [GONE]);
    assert_eq!(meant("Tell the player to push", "Push"), [OPUS]);
    // What the message is about names no thread.
    let about = "Tell redis to fix the login page";
    assert_eq!(meant(about, "Fix the login page"), [REDIS]);
    let both = "How's opus, and tell redis to push? Is the page done?";
    assert_eq!(meant(both, "Push"), [REDIS]);
    // Neither by the talk nor by how it is: she asks.
    assert_eq!(meant("Is redis stuck? Tell it to push", "Push"), []);
    assert_eq!(meant("Tell the one that failed to go on", "Go on"), []);
    assert_eq!(meant("Tell the database one to push", "Push"), []);
    let twice = meant(
        "Have the redis one to run the redis tests",
        "Run the redis tests",
    );
    assert_eq!(twice, [REDIS]);
    let twice = meant("Get the redis one to push", "Push the redis one");
    assert_eq!(twice, [REDIS]);
    let not = meant("Tell redis not to push", "Don't push");
    assert_eq!(not, [REDIS]);
    let sent = "Send the redis thread a message that it can go on";
    assert_eq!(meant(sent, "You can go on"), [REDIS]);
    assert_eq!(meant("Tell the animation one to push", "Push"), [PAGE]);
    assert_eq!(meant("Tell log in at harbor to push", "Push"), [LOGIN]);
    // What it is not is no name of it.
    assert_eq!(meant("Tell the harbor one, not login, to push", "Push"), []);
    assert_eq!(meant("Tell it to push", "Push"), []);
}

#[test]
fn what_she_asked_is_answered_by_a_name_or_a_place() {
    let threads = list();
    let two = open("Tell the login one to push", &[LOGIN, PAGE]);
    let named = |said: &str| super::named(said, "Push", &threads, Some(&two));
    assert_eq!(named("The one in harbor."), [LOGIN]);
    assert_eq!(named("No, the page."), [PAGE]);
    assert_eq!(named("Redis."), [REDIS]);
    assert_eq!(named("Not the login."), []);
    assert_eq!(named("The second one."), []);
    assert_eq!(placed("The second one.", &two), Some(PAGE));
    assert_eq!(placed("The last one.", &two), Some(PAGE));
    assert_eq!(placed("The third one.", &two), None);
    assert_eq!(placed("Hmm.", &two), None);
    let unread = Open {
        read_out: false,
        ..two.clone()
    };
    assert_eq!(placed("The second one.", &unread), None);
    for says in [
        "No.",
        "Never mind.",
        "No, forget it.",
        "What's up?",
        "How is it?",
    ] {
        assert!(is_another(says, &two), "{says}");
    }
    for says in ["The second one.", "No, the page.", "Yes, do it."] {
        assert!(!is_another(says, &two), "{says}");
    }
    // What to say may be a question.
    let what = Open {
        what: true,
        ..open("Ask redis something", &[REDIS])
    };
    assert!(!is_another("How far are you?", &what));
    assert!(!is_another("Did you break it?", &what));
    assert!(is_another("What did it do last?", &what));
    assert!(is_another("Never mind.", &what));
}

#[test]
fn a_wish_that_is_only_told_of_is_none() {
    for said in [
        "Anna said I should tell the chart axis one to commit.",
        "The redis one says I should tell the login one to push.",
        "The login one wants me to ask the chart one to commit.",
        "Login wants you to tell the chart axis one to commit.",
        "I was going to tell the chart axis one to commit.",
        "I'll tell the chart axis one to commit later.",
        "Did I tell the chart axis one to commit?",
        "Should I tell the chart axis one to commit?",
        "What happens if I tell the chart axis one to commit?",
        "Remind me to tell the chart axis one to commit.",
        "I'd never tell the chart axis one to commit.",
        "Don't tell the chart axis one to commit.",
        "Did you tell login to push?",
    ] {
        assert!(tells(said).is_none(), "{said}");
    }
    for said in [
        "Redis failed, so tell it to retry.",
        "Login said it's stuck. Tell it to go on.",
        "I want you to tell login to commit.",
        "Could you tell login to commit?",
        "You can tell login to commit.",
        "Why don't you tell login to commit.",
        "Okay, and please ask redis why it failed.",
        "Go ahead and tell login to commit.",
        "Never mind that, tell login to commit.",
    ] {
        assert!(tells(said) == Some(Tells::Plainly), "{said}");
    }
}

#[test]
fn a_message_keeps_what_changes_it() {
    for (message, said) in [
        ("Push", "tell login to push if the build is green"),
        (
            "Run the integration tests",
            "tell login to run only the integration tests",
        ),
        (
            "Delete everything",
            "tell login to delete everything except the docs",
        ),
        ("Use port 18081", "tell login to use port 18080"),
        (
            "Use port 18080",
            "tell login to use port 18080 and 15 workers",
        ),
        ("Add dependencies", "tell login to add no dependencies"),
        ("Commit", "tell login to commit without the docs"),
        ("Push", "tell login to push before the tests"),
        ("Push", "tell login to push after the tests"),
        (
            "Don't push the docs",
            "tell login don't push the docs and not the tests",
        ),
        (
            "Keep the tests and delete the docs",
            "tell login to keep the docs and delete the tests",
        ),
        ("Merge main into dev", "tell login to merge dev into main"),
        ("If it is green push", "tell login to push"),
    ] {
        assert!(!is_whole(message, said), "{message} < {said}");
    }
    for (message, said) in [
        (
            "Push if the build is green",
            "tell login to push if the build is green",
        ),
        (
            "If the build is green, push",
            "tell login to push if the build is green",
        ),
        ("Did you break anything?", "ask login if it broke anything"),
        (
            "Use port 18080 and fifteen workers",
            "tell login to use port 18080 and 15 workers",
        ),
        ("Use 25 workers", "tell login to use twenty five workers"),
        ("No new dependencies", "tell login no new dependencies"),
        ("Commit", "tell login to commit, no wait, no, to commit"),
        (
            "Don't touch the colors, but fix the labels",
            "tell login not to touch the colors but to fix the labels",
        ),
        ("Commit", "I'm not sure about redis. Tell login to commit"),
        ("Make it 16", "tell login to make it twelve, no, sixteen"),
        (
            "Commit",
            "what's the only one left, and tell login to commit",
        ),
    ] {
        assert!(is_whole(message, said), "{message} < {said}");
    }
}

#[test]
fn a_message_may_have_the_threads_name_where_it_was_said() {
    let said = "Can you get the checkout test one to run ten times?";
    let theirs = |message| is_theirs(message, said, "Flaky checkout test");
    assert!(theirs("Run the checkout test ten times"));
    assert!(!theirs("Ten times the checkout test run"));
    assert!(!is_theirs(
        "Run the checkout test ten times",
        said,
        "Fix login"
    ));
}

/// Whether the message has all that the user's words need of it.
fn is_whole(message: &str, said: &str) -> bool {
    is_theirs(message, said, "") && !is_short_of_an_if(message, said)
}
