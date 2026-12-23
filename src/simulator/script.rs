//! Turns put together from what a project's [`Kit`] has: what an agent
//! would do for a prompt, as steps for [`super::Simulator`] to play. The
//! same randomness makes the same turn.

use std::borrow::Cow;

use nsh_core::prelude::SharedString;

use super::Rng;
use super::kits::{Edit, Kit, Read, Run, Search};
use crate::agent::{FileDiff, Millis, Permission, PlanStep, StepState, Tool};

/// What an agent does next in a turn.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Step {
    Pause(Millis),
    Think(Cow<'static, str>),
    Say(Cow<'static, str>),
    Call(Call),
    /// The call, once the user allows it.
    Ask {
        call: Call,
        reason: &'static str,
    },
    /// The turn's plan, so many of its steps done.
    Plan {
        steps: &'static [&'static str],
        done: usize,
    },
    Question {
        text: &'static str,
        choices: &'static [&'static str],
    },
    /// The conversation takes this many more tokens.
    Context(u32),
    Fail(&'static str),
}

/// A call of a tool, and what comes of it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Call {
    pub(super) tool: Tool,
    pub(super) output: &'static str,
    pub(super) took: Millis,
    pub(super) succeeds: bool,
}

const REFUSED: &str = "Understood, I'll leave that alone. Nothing was changed.\n\nTell me how you'd like it done and I'll continue from there.";

/// Why a turn fails now and then.
pub(super) const OVERLOADED: &str = "The provider is overloaded. Try again in a moment.";

/// What the agent says where it was not allowed something.
pub(super) fn refused() -> Step {
    Step::Say(Cow::Borrowed(REFUSED))
}

/// How the agent takes the answer to its question.
pub(super) fn answered(answer: &str) -> Step {
    Step::Say(Cow::Owned(format!(
        "**{}** it is. I'll continue with that.",
        answer.trim().trim_end_matches('.')
    )))
}

/// A turn for `prompt`: an explanation for a question, else work.
pub(super) fn turn(kit: &'static Kit, prompt: &str, may: Permission, rng: &mut Rng) -> Vec<Step> {
    if asks_only(prompt) {
        return explanation(kit, rng);
    }
    let mut steps = vec![
        Step::Pause(rng.between(500, 1_100)),
        Step::Think(Cow::Borrowed(rng.pick(kit.thoughts))),
        Step::Say(Cow::Borrowed(rng.pick(kit.openings))),
    ];
    let planned = rng.chance(60);
    let plan = |done| Step::Plan {
        steps: kit.plan,
        done,
    };
    if planned {
        steps.push(plan(0));
    }
    steps.push(search(rng.pick(kit.searches)));
    for read in rng.some(kit.reads, 1, 2) {
        steps.push(self::read(read));
        steps.push(Step::Pause(rng.between(200, 700)));
    }
    if planned {
        steps.push(plan(1));
    }
    if rng.chance(18) {
        let ask = rng.pick(kit.questions);
        steps.push(Step::Question {
            text: ask.text,
            choices: ask.choices,
        });
    }

    // At most one thing a turn is asked for: more would be a chore.
    let mut asked = may == Permission::Full;
    let edits = rng.some(kit.edits, 1, 2);
    for (at, edit) in edits.iter().enumerate() {
        if at > 0 {
            steps.push(Step::Think(Cow::Borrowed(rng.pick(kit.thoughts))));
        }
        let asks = !asked && may == Permission::Ask && rng.chance(25);
        asked |= asks;
        steps.push(self::edit(edit, asks));
    }
    if planned {
        steps.push(plan(kit.plan.len() - 1));
    }
    let run = rng.pick(kit.commands);
    let asks = !asked && rng.chance(55);
    steps.push(command(run, asks));
    if !run.succeeds {
        // What went wrong is put right, and checked again.
        steps.push(Step::Think(Cow::Borrowed(rng.pick(kit.thoughts))));
        steps.push(self::edit(rng.pick(kit.edits), false));
        if let Some(run) = kit.commands.iter().find(|run| run.succeeds) {
            steps.push(command(run, false));
        }
    }
    if planned {
        steps.push(plan(kit.plan.len()));
    }
    steps.push(Step::Context(rng.between(2_500, 9_000) as u32));
    if rng.chance(4) {
        steps.push(Step::Fail(OVERLOADED));
    }
    steps.push(Step::Say(Cow::Borrowed(rng.pick(kit.answers))));
    steps
}

/// A turn that works through the whole project and takes a few minutes: what
/// runs already as the app starts.
pub(super) fn long_turn(kit: &'static Kit, rng: &mut Rng) -> Vec<Step> {
    let mut steps = Vec::new();
    for round in 0..4 {
        let part = turn(kit, "", Permission::Full, rng);
        steps.extend(part.into_iter().filter(|step| {
            // It is to go on by itself, and a plan is of one of its rounds.
            !matches!(
                step,
                Step::Question { .. } | Step::Plan { .. } | Step::Fail(_)
            )
        }));
        if round < 3 {
            steps.push(Step::Pause(rng.between(600, 1_600)));
        }
    }
    steps
}

/// A turn that only writes, for the stress of it.
pub(super) fn stream(kit: &'static Kit, rng: &mut Rng) -> Vec<Step> {
    let mut steps = vec![
        Step::Pause(rng.between(50, 900)),
        Step::Think(Cow::Borrowed(rng.pick(kit.thoughts))),
    ];
    let first = rng.between(0, kit.answers.len() as i64 - 1) as usize;
    for answer in kit.answers.iter().cycle().skip(first).take(3) {
        steps.push(Step::Say(Cow::Borrowed(answer)));
        steps.push(Step::Say(Cow::Borrowed("\n\n")));
    }
    steps.push(Step::Context(rng.between(500, 1_500) as u32));
    steps
}

fn explanation(kit: &'static Kit, rng: &mut Rng) -> Vec<Step> {
    let mut steps = vec![
        Step::Pause(rng.between(400, 900)),
        Step::Think(Cow::Borrowed(rng.pick(kit.thoughts))),
        search(rng.pick(kit.searches)),
    ];
    steps.extend(rng.some(kit.reads, 1, 2).into_iter().map(read));
    steps.push(Step::Context(rng.between(1_500, 5_000) as u32));
    steps.push(Step::Say(Cow::Borrowed(rng.pick(kit.explanations))));
    steps
}

/// Whether the prompt is a question and asks for nothing to be done.
fn asks_only(prompt: &str) -> bool {
    const ORDERS: [&str; 10] = [
        "add",
        "change",
        "do ",
        "fix",
        "implement",
        "make",
        "move",
        "remove",
        "rename",
        "write",
    ];
    let prompt = prompt.trim().to_lowercase();
    prompt.ends_with('?') && !ORDERS.iter().any(|order| prompt.starts_with(order))
}

fn shared(text: &'static str) -> SharedString {
    SharedString::from(text)
}

pub(super) fn search(search: &'static Search) -> Step {
    Step::Call(Call {
        tool: Tool::Search {
            query: shared(search.query),
            path: shared(search.path),
        },
        output: search.output,
        took: 420,
        succeeds: true,
    })
}

pub(super) fn read(read: &'static Read) -> Step {
    let last = read.from + (read.output.lines().count() as u32).saturating_sub(1);
    Step::Call(Call {
        tool: Tool::Read {
            path: shared(read.path),
            lines: (read.from, last),
        },
        output: read.output,
        took: 260,
        succeeds: true,
    })
}

pub(super) fn edit(edit: &'static Edit, asks: bool) -> Step {
    let call = Call {
        tool: Tool::Edit(FileDiff::parse(edit.path, edit.from, edit.patch)),
        output: "",
        took: 700,
        succeeds: true,
    };
    asked(call, edit.reason, asks)
}

pub(super) fn command(run: &'static Run, asks: bool) -> Step {
    let call = Call {
        tool: Tool::Command {
            line: shared(run.line),
        },
        output: run.output,
        took: run.took,
        succeeds: run.succeeds,
    };
    asked(call, run.reason, asks)
}

fn asked(call: Call, reason: &'static str, asks: bool) -> Step {
    if asks {
        Step::Ask { call, reason }
    } else {
        Step::Call(call)
    }
}

/// `steps` with the first `done` of them done, and the next one under way.
pub(super) fn plan(steps: &'static [&'static str], done: usize) -> Vec<PlanStep> {
    steps
        .iter()
        .enumerate()
        .map(|(at, &text)| PlanStep {
            text: shared(text),
            state: match at.cmp(&done) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => StepState::Doing,
                std::cmp::Ordering::Greater => StepState::Waiting,
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_explained_and_an_order_is_worked_on() {
        assert!(asks_only("How does the sync work?"));
        for order in ["Fix the login", "Add a test, will you?", "", "Shorter."] {
            assert!(!asks_only(order), "{order}");
        }
    }

    #[test]
    fn full_access_asks_for_nothing_and_accepted_edits_go_through() {
        for seed in 0..200 {
            for kit in &super::super::kits::KITS {
                let asks = |may| {
                    turn(kit, "Fix it", may, &mut Rng::new(seed))
                        .into_iter()
                        .filter_map(|step| match step {
                            Step::Ask { call, .. } => Some(call.tool),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                assert!(asks(Permission::Full).is_empty());
                let of_edits = asks(Permission::Edit);
                assert!(!of_edits.iter().any(|tool| matches!(tool, Tool::Edit(_))));
                assert!(asks(Permission::Ask).len() <= 1);
            }
        }
    }
}
