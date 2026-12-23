use nsh_core::prelude::SharedString;

use super::*;
use crate::agent::{Effort, Permission, TurnSetup};

const TICK: Millis = 16;

fn prompt(thread: u32, text: &str, permission: Permission) -> Order {
    Order {
        thread: ThreadId(thread),
        command: Command::Prompt {
            text: SharedString::from(text.to_owned()),
            setup: TurnSetup {
                folder: "~/Work/harbor".into(),
                provider: Provider::Anthropic,
                model: "Opus".into(),
                effort: Effort::Medium,
                permission,
            },
        },
    }
}

/// Agents of which only those that are prompted work.
fn quiet() -> Simulator {
    let mut simulator = Simulator::new(0);
    simulator.runs.clear();
    simulator
}

/// Everything reported from `from` to `to`, asked for every `tick`.
fn reports(simulator: &mut Simulator, from: Millis, to: Millis, tick: Millis) -> Vec<Report> {
    let mut reports = Vec::new();
    let mut now = from;
    while now < to {
        now = (now + tick).min(to);
        simulator.collect(now, &mut reports);
    }
    reports
}

/// The question or the approval the last report asks.
fn asked(reports: &[Report]) -> Option<RequestId> {
    match &reports.last()?.event {
        Event::ApprovalAsked(asked) => Some(asked.request),
        Event::QuestionAsked(asked) => Some(asked.request),
        _ => None,
    }
}

/// A turn that comes to ask for something to be allowed, and what it
/// reported until then.
fn until_approval() -> (Simulator, u32, RequestId, Vec<Report>) {
    for thread in 100..160 {
        let mut simulator = quiet();
        simulator.order(0, prompt(thread, "Fix it", Permission::Ask));
        let told = reports(&mut simulator, 0, 600_000, 1_000);
        if let (Some(request), true) = (
            asked(&told),
            matches!(
                told.last().map(|report| &report.event),
                Some(Event::ApprovalAsked(_))
            ),
        ) {
            return (simulator, thread, request, told);
        }
    }
    panic!("no turn of sixty asks for anything");
}

#[test]
fn the_same_commands_make_the_same_reports_whatever_the_ticks() {
    let run = |tick| {
        let mut simulator = Simulator::new(0);
        simulator.order(0, prompt(20, "Fix the login", Permission::Full));
        simulator.order(0, prompt(21, "How does it work?", Permission::Full));
        reports(&mut simulator, 0, 90_000, tick)
    };
    let one = run(TICK);
    assert!(one.len() > 1_000);
    assert_eq!(one, run(TICK));
    assert_eq!(one, run(977));
    assert_eq!(one, run(90_000));
}

#[test]
fn twice_the_speed_tells_the_same_in_half_the_time() {
    let run = |speed, time| {
        let mut simulator = quiet();
        simulator.control(0, Control::Speed(speed));
        simulator.order(0, prompt(20, "Fix the login", Permission::Full));
        let reports = reports(&mut simulator, 0, time, TICK);
        reports
            .into_iter()
            .map(|report| report.event)
            .collect::<Vec<_>>()
    };
    assert_eq!(run(1.0, 20_000), run(2.0, 10_000));
}

#[test]
fn a_turn_ends_and_the_agent_rests() {
    let mut simulator = quiet();
    simulator.order(0, prompt(20, "Fix the login", Permission::Full));
    assert!(simulator.due().is_some());
    let mut told = Vec::new();
    let mut now = 0;
    while let Some(due) = simulator.due() {
        now = due.max(now);
        simulator.collect(now, &mut told);
        if let Some(request) = asked(&told) {
            let command = Command::Reply {
                request,
                text: "The first".into(),
            };
            let thread = ThreadId(20);
            simulator.order(now, Order { thread, command });
        }
    }
    assert!(matches!(
        told.last().map(|report| &report.event),
        Some(Event::TurnEnded(_))
    ));
    // Each call that began ended, in the order they began.
    let began: Vec<_> = told
        .iter()
        .filter_map(|report| match report.event {
            Event::ToolStarted { call, .. } => Some(call),
            _ => None,
        })
        .collect();
    let ended: Vec<_> = told
        .iter()
        .filter_map(|report| match report.event {
            Event::ToolEnded { call, .. } => Some(call),
            _ => None,
        })
        .collect();
    assert!(!began.is_empty());
    assert_eq!(began, ended);
}

#[test]
fn an_approval_blocks_the_turn_until_it_is_given() {
    let (mut simulator, thread, request, told) = until_approval();
    let Some(Event::ApprovalAsked(asked)) = told.last().map(|report| report.event.clone()) else {
        panic!("an approval was asked for");
    };
    assert_eq!(simulator.due(), None);
    assert!(reports(&mut simulator, 600_000, 900_000, TICK).is_empty());

    // An answer to something else is none.
    let decide = |request, decision| Order {
        thread: ThreadId(thread),
        command: Command::Decide { request, decision },
    };
    simulator.order(900_000, decide(RequestId(9_999), Decision::AllowOnce));
    assert_eq!(simulator.due(), None);

    // The call that was asked for is the next thing done.
    simulator.order(900_000, decide(request, Decision::AllowOnce));
    let after = reports(&mut simulator, 900_000, 905_000, TICK);
    let Event::ToolStarted { tool, .. } = &after[0].event else {
        panic!("the call begins, not {:?}", after[0]);
    };
    assert_eq!(*tool, asked.tool);
}

#[test]
fn a_denied_call_is_not_made_and_the_turn_ends() {
    let (mut simulator, thread, request, _) = until_approval();
    let command = Command::Decide {
        request,
        decision: Decision::Deny,
    };
    let thread = ThreadId(thread);
    simulator.order(600_000, Order { thread, command });
    let after = reports(&mut simulator, 600_000, 660_000, TICK);
    assert!(
        !after
            .iter()
            .any(|report| matches!(report.event, Event::ToolStarted { .. }))
    );
    assert_eq!(
        after.last().map(|report| &report.event),
        Some(&Event::TurnEnded(TurnOutcome::Finished))
    );
}

#[test]
fn what_is_always_allowed_is_not_asked_for_again() {
    let (mut simulator, thread, request, told) = until_approval();
    let Some(Event::ApprovalAsked(asked)) = told.last().map(|report| report.event.clone()) else {
        panic!("an approval was asked for");
    };
    let thread = ThreadId(thread);
    let command = Command::Decide {
        request,
        decision: Decision::AllowAlways,
    };
    simulator.order(600_000, Order { thread, command });
    assert!(simulator.memories[&thread].allows(&asked.tool));
}

#[test]
fn a_stop_silences_the_agent_at_any_point() {
    for now in [1_500, 3_000, 9_000, 20_000] {
        let mut simulator = quiet();
        simulator.order(0, prompt(20, "Fix the login", Permission::Full));
        assert!(!reports(&mut simulator, 0, now, TICK).is_empty());
        simulator.order(
            now,
            Order {
                thread: ThreadId(20),
                command: Command::Stop,
            },
        );
        assert_eq!(simulator.due(), None);
        assert!(reports(&mut simulator, now, now + 60_000, TICK).is_empty());
    }
}
