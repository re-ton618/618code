//! What fills the model's context, in the words OMP 19.8 tells it with.

use serde_json::{Value, json};

use super::{Bench, result, setup};
use crate::agent::{Command, ContextParts, Event, Permission, TurnSetup};
use crate::omp::RESTS;
use crate::omp::context::COUNTS;
use crate::omp::process::Line;
use crate::testing::Fake;

/// As it told it in the middle of a turn.
const TOLD: &str = "\
Context window: 1048576 tokens (1% used)
  System prompt    [░░░░░░░░░░░░░░░░░░░░░░░░] 0%  3023 tokens
  System tools     [░░░░░░░░░░░░░░░░░░░░░░░░] 1%  6000 tokens
  System context   [░░░░░░░░░░░░░░░░░░░░░░░░] 0%  930 tokens
  Instruction files [░░░░░░░░░░░░░░░░░░░░░░░░] 0%  200 tokens
  Skills           [░░░░░░░░░░░░░░░░░░░░░░░░] 0%  1238 tokens
  Messages         [░░░░░░░░░░░░░░░░░░░░░░░░] 0%  985 tokens
  Auto-compact buf [████████░░░░░░░░░░░░░░░░] 34%  358576 tokens
  Free             [████████████████░░░░░░░░] 65%  677624 tokens";

fn output(text: &str) -> Value {
    json!({ "type": "command_output", "text": text })
}

fn done(id: &str) -> Value {
    json!({
        "id": id, "type": "response", "command": "prompt", "success": true,
        "data": { "agentInvoked": false },
    })
}

fn asks() -> Command {
    Command::TellContext(setup())
}

fn told() -> Event {
    let parts = [
        ("System prompt", 3_023),
        ("Tools", 6_000),
        ("System context", 930),
        ("Instruction files", 200),
        ("Skills", 1_238),
        ("Messages", 985),
    ];
    Event::ContextTold(Ok(ContextParts {
        room: 1_048_576,
        parts: parts.map(|(name, tokens)| (name.into(), tokens)).to_vec(),
        kept_free: 358_576,
        counts: COUNTS,
    }))
}

fn lost(events: &[Event]) -> bool {
    matches!(events, [Event::ContextTold(Err(_))])
}

#[test]
fn it_is_asked_of_the_process_there_is_in_a_turn_too_and_is_no_part_of_that() {
    let (mut bench, id) = Bench::prompted(setup());
    assert_eq!(bench.order(asks()), []);
    let line = json!({ "id": "parts", "type": "prompt", "message": "/context" });
    assert_eq!(bench.fake.told(), [Line::Json(line)]);
    // Pressed again before the answer, it is asked once.
    bench.order(asks());
    assert_eq!(bench.told(), [""; 0]);
    let answer = told();
    let Event::ContextTold(Ok(parts)) = &answer else {
        unreachable!()
    };
    // As OMP adds it up, which is what its state has too.
    assert_eq!((parts.used(), parts.free()), (12_376, 677_624));
    assert_eq!(bench.says(output(TOLD)), [answer]);
    assert_eq!(bench.says(done("parts")), []);
    assert_eq!(bench.says(result(&id, "completed")).len(), 1, "it went on");
    assert_eq!(bench.fake.started(), 1);
}

#[test]
fn a_thread_that_rested_takes_a_process_for_it_which_is_only_asked() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(result(&id, "completed"));
    bench.now += RESTS;
    bench.omp.tidy(bench.now, &mut Vec::new());
    assert!(bench.fake.ended(0));
    bench.order(Command::TellContext(TurnSetup {
        session: Some("s-1".into()),
        ..setup()
    }));
    assert_eq!(bench.fake.started(), 2);
    assert!(bench.fake.args().ends_with("--session-id s-1"));
    bench.told();
    bench.fake.is_ready("acme/one");
    bench.events();
    assert_eq!(bench.told(), ["prompt"]);
    // It stays until it has answered.
    bench.now += RESTS;
    bench.omp.tidy(bench.now, &mut Vec::new());
    assert!(!bench.fake.ended(1));
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

#[test]
fn it_is_told_while_a_stop_is_on_its_way() {
    let (mut bench, _) = Bench::prompted(setup());
    bench.order(Command::Stop);
    bench.order(asks());
    assert_eq!(bench.told(), ["abort", "prompt"]);
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

#[test]
fn what_the_user_asked_with_the_command_is_told_to_them() {
    let mut bench = Bench::new();
    let typed = |text: &'static str| Command::Prompt {
        text: text.into(),
        files: Vec::new(),
        setup: setup(),
    };
    bench.order(typed("/context"));
    bench.fake.is_ready("acme/one");
    bench.events();
    let id = Fake::prompt(&bench.fake.told()).unwrap();
    bench.order(asks());
    assert_eq!(bench.told(), [""; 0], "it waits for that");
    assert!(matches!(bench.says(output(TOLD))[..], [Event::Printed(_)]));
    assert_eq!(bench.says(done(&id)).len(), 1);
    assert_eq!(bench.told(), ["prompt"]);
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

#[test]
fn where_there_is_no_answer_it_says_so() {
    let (mut bench, _) = Bench::prompted(setup());
    bench.order(asks());
    let none = "Context usage is unavailable: no model is selected for this session.";
    let why = "OMP cannot tell: no model is selected for this session.";
    let lacks = Event::ContextTold(Err(why.into()));
    assert_eq!(bench.says(output(none)), [lacks]);

    // Another version may tell it in other words, which are not guessed.
    bench.order(asks());
    assert!(lost(&bench.says(output("Context: 12k of 1M"))));
    assert_eq!(bench.says(done("parts")), []);

    bench.order(asks());
    let refused = json!({
        "id": "parts", "type": "response", "command": "prompt", "success": false,
        "error": "Busy.",
    });
    let busy = Event::ContextTold(Err("Busy.".into()));
    assert_eq!(bench.says(refused), [busy]);

    bench.order(asks());
    bench.fake.is_gone(0, "It crashed.");
    let events = bench.events();
    let crashed = Event::ContextTold(Err("It crashed.".into()));
    assert!(events.contains(&crashed), "{events:?}");
}

#[test]
fn a_question_outlives_a_process_that_gives_way_to_another() {
    let (mut bench, id) = Bench::prompted(setup());
    bench.says(result(&id, "completed"));
    bench.order(asks());
    bench.prompt(TurnSetup {
        permission: Permission::Full,
        ..setup()
    });
    bench.fake.is_gone(0, "");
    assert_eq!(bench.events(), []);
    bench.told();
    bench.fake.is_ready("acme/one");
    bench.events();
    assert_eq!(bench.told(), ["prompt", "prompt"]);
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

/// What OMP says where counting fails, and what other versions may say.
const UNREAD: [&str; 3] = [
    "Context usage is unavailable.",
    "Context\nWindow: 200000\nUsed: 12000",
    "Context window: 1,048,576 tokens (1% used)\n  Skills [█░] 0%  1,238 tokens",
];

#[test]
fn an_answer_that_cannot_be_read_is_never_the_users() {
    for unread in UNREAD {
        let (mut bench, id) = Bench::prompted(setup());
        bench.order(asks());
        assert!(lost(&bench.says(output(unread))), "{unread}");
        assert_eq!(bench.says(done("parts")), []);
        assert_eq!(bench.says(result(&id, "completed")).len(), 1);

        // OMP answers `/compact` first, and then goes on with it.
        let (mut bench, id) = compacting();
        bench.order(asks());
        let mut events = bench.says(output(unread));
        events.extend(bench.says(done("parts")));
        assert!(lost(&events), "{unread}: {events:?}");
        // What the command says itself still ends it.
        let events = bench.says(output("Nothing to compact"));
        assert!(
            matches!(events[..], [Event::Printed(_), Event::TurnEnded(_)]),
            "{id}: {events:?}"
        );
    }
}

/// One whose user sent `/compact`, which is under way, and the id of that.
fn compacting() -> (Bench, String) {
    let mut bench = Bench::new();
    bench.order(Command::Prompt {
        text: "/compact".into(),
        files: Vec::new(),
        setup: setup(),
    });
    bench.fake.is_ready("acme/one");
    bench.events();
    let id = Fake::prompt(&bench.fake.told()).unwrap();
    bench.says(done(&id));
    bench.says(json!({ "type": "manual_compaction_start" }));
    (bench, id)
}

#[test]
fn what_a_command_of_the_users_says_meanwhile_is_theirs() {
    let says = "Nothing to compact (session too small)";
    for (answer, read) in [(TOLD, true), (UNREAD[0], false), (UNREAD[1], false)] {
        let (mut bench, _) = compacting();
        bench.order(asks());
        let mut events = bench.says(output(says));
        events.extend(bench.says(output(answer)));
        events.extend(bench.says(done("parts")));
        let [printed, ended, parts] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(*printed, Event::Printed(says.into()));
        assert!(matches!(ended, Event::TurnEnded(_)));
        assert!(matches!(parts, Event::ContextTold(told) if told.is_ok() == read));
    }

    // Another response comes first: it was not the answer.
    let (mut bench, _) = compacting();
    bench.order(asks());
    assert_eq!(bench.says(output(says)), []);
    let events = bench.says(json!({ "id": "effort", "type": "response", "success": true }));
    assert!(matches!(
        events[..],
        [Event::Printed(_), Event::TurnEnded(_)]
    ));
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

#[test]
fn the_last_words_of_a_stopped_command_are_not_the_answer() {
    let (mut bench, _) = compacting();
    bench.order(Command::Stop);
    bench.order(asks());
    assert_eq!(bench.says(output("Compaction cancelled")), []);
    assert_eq!(bench.says(output(TOLD)), [told()]);
}

#[test]
fn figures_that_do_not_add_up_to_what_omp_says_are_not_shown() {
    for (was, is) in [
        ("Auto-compact buf", "Reserved        "),
        ("  Free  ", "  Left  "),
        (
            "Messages         [░░░░░░░░░░░░░░░░░░░░░░░░] 0%",
            "Messages  0%",
        ),
        ("(1% used)", "(40% used)"),
        (" (1% used)", ""),
    ] {
        assert!(TOLD.contains(was));
        let (mut bench, _) = Bench::prompted(setup());
        bench.order(asks());
        assert!(lost(&bench.says(output(&TOLD.replace(was, is)))), "{was}");
    }
    // What comes under the parts, of another setting, is none of them.
    let (mut bench, _) = Bench::prompted(setup());
    bench.order(asks());
    let more =
        "\nSnapcompact (estimated wire savings):\n  Estimated next request: ~9 tokens on the wire";
    assert_eq!(bench.says(output(&format!("{TOLD}{more}"))), [told()]);
}
