//! Code that a folder brings: nothing starts there before the user was asked,
//! nor with any of it where they said no.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::*;
use crate::agent::{Brought, SideOrder, Trust};
use crate::testing::Folder;

const EXTENSION: &str = ".omp/extensions/a.ts";

/// An agent that loads code, and a folder that brings some.
fn bench(name: &str) -> (Bench, Folder, TurnSetup) {
    let bench = Bench::new();
    bench.fake.loads_code.store(true, Ordering::Relaxed);
    let folder = Folder::new(name, &[(EXTENSION, "1")]);
    let setup = TurnSetup {
        folder: folder.to_string_lossy().into_owned().into(),
        permission: Permission::Full,
        ..setup()
    };
    (bench, folder, setup)
}

/// What comes of the look at the folder.
fn looked(bench: &mut Bench) -> Vec<Event> {
    let began = Instant::now();
    let heard = loop {
        if let Ok(heard) = bench.hears.try_recv() {
            break heard;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "it does not look"
        );
        std::thread::sleep(Duration::from_millis(1));
    };
    let mut reports = Vec::new();
    bench.omp.take(bench.now, heard, &mut reports);
    events(reports)
}

fn asked(mut events: Vec<Event>) -> Brought {
    // What reads the past tells what it is given too.
    events.retain(|event| !matches!(event, Event::RunsWith(_)));
    match <[Event; 1]>::try_from(events) {
        Ok([Event::Brings(brought)]) => brought,
        other => panic!("{other:?}"),
    }
}

fn answer(brought: &Brought, runs: bool) -> Trust {
    let mark = brought.mark.to_string();
    Trust { runs, mark }
}

#[test]
fn a_message_waits_for_the_answer_and_goes_then() {
    for runs in [true, false] {
        let (mut bench, _folder, setup) = bench("trust-message");
        let within = setup.folder.to_string();
        assert!(bench.prompt(setup).is_empty());
        let brought = asked(looked(&mut bench));
        assert_eq!(brought.files, ".omp/extensions/a.ts (extension)");
        assert_eq!(bench.fake.started(), 0);
        assert!(
            bench
                .order(Command::Trust(answer(&brought, runs)))
                .is_empty()
        );
        assert!(looked(&mut bench).is_empty());
        let args = bench.fake.args();
        let named = ["-e ", &crate::files::whole(&within, EXTENSION)].concat();
        assert!(args.contains("--no-extensions"), "{args}");
        assert_eq!(args.contains(&named), runs, "{args}");
        assert_eq!(args.contains(&format!("--cwd {within}")), !runs, "{args}");
        assert_eq!(bench.fake.folder() == within, runs);
        bench.fake.is_ready("acme/one");
        bench.events();
        assert!(Fake::prompt(&bench.fake.told()).is_some());
    }
}

#[test]
fn all_that_starts_an_agent_waits() {
    let of = |setup: &TurnSetup| {
        [
            Command::Remember(setup.clone()),
            Command::TellContext(setup.clone()),
            Command::Side(SideOrder::Remember(setup.clone())),
            Command::Side(SideOrder::Ask {
                question: "Why?".into(),
                files: Vec::new(),
                setup: setup.clone(),
            }),
        ]
    };
    let (_, _folder, setup) = bench("trust-all");
    for command in of(&setup) {
        let mut bench = Bench::new();
        bench.fake.loads_code.store(true, Ordering::Relaxed);
        bench.order(command.clone());
        let brought = asked(looked(&mut bench));
        // The next that waits says so too.
        assert_eq!(asked(bench.order(command)), brought);
        bench.order(Command::Trust(answer(&brought, true)));
        looked(&mut bench);
        assert_eq!(bench.fake.started(), 1);
    }
}

#[test]
fn nothing_is_asked_of_the_folder_before_the_message() {
    let (mut bench, _folder, setup) = bench("trust-typed");
    bench.order(Command::Ready(setup.clone()));
    assert!(looked(&mut bench).is_empty());
    bench.prompt(setup);
    let brought = asked(looked(&mut bench));
    assert_eq!(bench.fake.started(), 0);
    bench.order(Command::Trust(answer(&brought, true)));
    looked(&mut bench);
    assert_eq!(bench.fake.started(), 1);
    // Sent while that is still looked at.
    let (mut bench, _folder, setup) = self::bench("trust-typed-fast");
    bench.order(Command::Ready(setup.clone()));
    bench.prompt(setup);
    asked(looked(&mut bench));
}

#[test]
fn it_is_asked_once_and_again_as_the_code_changes() {
    let (mut first, folder, mut setup) = bench("trust-again");
    first.prompt(setup.clone());
    let brought = asked(looked(&mut first));
    setup.trust = Some(answer(&brought, true));
    let start = |setup: &TurnSetup| {
        let mut bench = Bench::new();
        bench.fake.loads_code.store(true, Ordering::Relaxed);
        bench.prompt(setup.clone());
        let events = looked(&mut bench);
        (bench.fake.started(), events)
    };
    assert_eq!(start(&setup), (1, Vec::new()));
    std::fs::write(folder.join(EXTENSION), "2").unwrap();
    let (started, events) = start(&setup);
    let next = asked(events);
    assert_eq!(started, 0);
    // It changed once more before the answer.
    first.order(Command::Trust(answer(&brought, true)));
    assert_eq!(asked(looked(&mut first)), next);
    assert_eq!(first.fake.started(), 0);
}

#[test]
fn a_process_with_that_code_ends_once_it_may_not_run() {
    let (mut bench, _folder, mut setup) = bench("trust-back");
    bench.order(Command::TellContext(setup.clone()));
    let brought = asked(looked(&mut bench));
    setup.trust = Some(answer(&brought, true));
    bench.order(Command::Trust(answer(&brought, true)));
    looked(&mut bench);
    setup.trust = None;
    bench.prompt(setup);
    assert!(bench.fake.ended(0));
    bench.fake.is_gone(0, "");
    looked(&mut bench);
    asked(looked(&mut bench));
}

#[test]
fn a_stopped_message_starts_nothing_after_the_answer() {
    let (mut bench, _folder, setup) = bench("trust-stopped");
    bench.prompt(setup);
    let brought = asked(looked(&mut bench));
    bench.order(Command::Stop);
    bench.order(Command::Trust(answer(&brought, true)));
    assert!(bench.hears.try_recv().is_err());
    assert_eq!(bench.fake.started(), 0);
}

#[test]
fn a_folder_that_brings_nothing_is_not_asked_about() {
    let (mut bench, folder, setup) = bench("trust-nothing");
    std::fs::remove_file(folder.join(EXTENSION)).unwrap();
    let within = setup.folder.to_string();
    bench.prompt(setup);
    assert!(looked(&mut bench).is_empty());
    assert_eq!(bench.fake.folder(), within);
    // What an agent puts there is not loaded meanwhile.
    let args = bench.fake.args();
    let file = args.split_once("--config ").unwrap().1.split(' ').next();
    let says = std::fs::read_to_string(file.unwrap()).unwrap();
    let says: Value = serde_json::from_str(&says).unwrap();
    assert_eq!(says["mcp"]["enableProjectConfig"], false);
    assert_eq!(says["lsp"]["projectConfig"], false);
}
