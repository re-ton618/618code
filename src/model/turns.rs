//! The rows of a conversation, and what is told of its turns. A turn that
//! ended folds what was done in it to one row, until the user unfolds it;
//! what the user said while it went on stays. One that still runs shows
//! every entry, so nothing that waits for an answer is ever hidden.

use nsh_core::prelude::SharedString;

use super::conversation::{Entry, EntryId, EntryKind};
use super::{Model, Thread, ThreadId};
use crate::agent::Millis;

/// A row of a conversation's list. It names itself for good, as an entry
/// does: rows come and go around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Row {
    /// What was done in the turn that begins with this entry, in short. The
    /// entries follow it while they are unfolded.
    Work(EntryId),
    Entry(EntryId),
}

impl Row {
    /// What the rows are in the order of.
    fn place(self) -> (EntryId, bool) {
        match self {
            Self::Work(first) => (first, false),
            Self::Entry(entry) => (entry, true),
        }
    }
}

/// What was done in a turn, in short.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Work {
    pub(crate) took: Millis,
    /// Everything the agent did but what it said in between.
    pub(crate) steps: usize,
    /// How often it said something in between.
    pub(crate) said: usize,
    pub(crate) changed: Vec<ChangedFile>,
}

/// A file a turn changed, over all of its edits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChangedFile {
    pub(crate) path: SharedString,
    pub(crate) added: u32,
    pub(crate) removed: u32,
}

// Selects.

/// The rows of the thread's conversation, in their order.
pub(crate) fn rows(model: &Model, thread: ThreadId) -> Vec<Row> {
    let mut rows = Vec::new();
    let Some(thread) = model.threads.get(&thread) else {
        return rows;
    };
    let entries = |from: EntryId, to: EntryId| (from.0..to.0).map(|at| Row::Entry(EntryId(at)));
    let mut next = thread.conversation.first();
    for turn in thread.conversation.turns() {
        rows.extend(entries(next, turn.first));
        let done = thread.conversation.between(turn.first, turn.answer);
        if done.iter().any(|entry| !entry.kind.is_users()) {
            rows.push(Row::Work(turn.first));
        }
        let unfolded = thread.view.unfolded_turns.contains(&turn.first);
        let work = entries(turn.first, turn.answer).zip(done);
        let shown = work.filter(|(_, entry)| unfolded || entry.kind.is_users());
        rows.extend(shown.map(|(row, _)| row));
        next = EntryId(turn.end.0 + 1);
        rows.extend(entries(turn.answer, next));
    }
    rows.extend(entries(next, EntryId(thread.conversation.len() as u32)));
    rows
}

/// Where `row` is among `rows`. An entry that is folded away is where the
/// row before it is.
pub(crate) fn index_of(rows: &[Row], row: Row) -> usize {
    let after = rows.partition_point(|of| of.place() <= row.place());
    after.saturating_sub(1)
}

/// Whether the turn that begins with `first` shows what was done in it.
pub(crate) fn unfolded(model: &Model, thread: ThreadId, first: EntryId) -> bool {
    model
        .threads
        .get(&thread)
        .is_some_and(|thread| thread.view.unfolded_turns.contains(&first))
}

/// What was done in the turn that begins with `first`; none where that is
/// nothing.
pub(crate) fn work(model: &Model, thread: ThreadId, first: EntryId) -> Option<Work> {
    let thread = model.threads.get(&thread)?;
    let turn = thread.conversation.turn_of(first)?;
    let EntryKind::TurnEnd { took, .. } = thread.conversation.get(turn.end)?.kind else {
        return None;
    };
    let done = thread.conversation.between(turn.first, turn.answer);
    let of_agent = || done.iter().filter(|entry| !entry.kind.is_users());
    of_agent().next()?;
    let is_step = |entry: &&Entry| !matches!(entry.kind, EntryKind::Assistant { .. });
    Some(Work {
        took,
        steps: of_agent().filter(is_step).count(),
        said: of_agent().filter(|entry| !is_step(entry)).count(),
        changed: changed(done),
    })
}

/// What the agent answered in the turn that ends with `end`, in Markdown;
/// empty where it did not.
pub(crate) fn answer(model: &Model, thread: ThreadId, end: EntryId) -> String {
    let said = |thread: &Thread| {
        let turn = thread.conversation.turn_of(end)?;
        let said = thread.conversation.between(turn.answer, turn.end);
        let texts = said.iter().filter_map(|entry| match &entry.kind {
            EntryKind::Assistant { text, .. } => Some(without_blank_ends(text)),
            EntryKind::Printed(text) => Some(text.as_str()),
            _ => None,
        });
        Some(texts.collect::<Vec<_>>().join("\n\n"))
    };
    model
        .threads
        .get(&thread)
        .and_then(said)
        .unwrap_or_default()
}

/// The answer of the last turn that ended.
pub(crate) fn last_answer(model: &Model, thread: ThreadId) -> String {
    let of = model.threads.get(&thread);
    let turn = of.and_then(|of| of.conversation.turns().last());
    turn.map(|turn| answer(model, thread, turn.end))
        .unwrap_or_default()
}

/// `text` without the blank lines around it. Its first line keeps its
/// indent, which may make it code.
fn without_blank_ends(text: &str) -> &str {
    let text = text.trim_end();
    let blank = text.len() - text.trim_start().len();
    let first = text[..blank].rfind('\n').map_or(0, |end| end + 1);
    &text[first..]
}

/// What `entries` changed, the file they came to first first.
fn changed(entries: &[Entry]) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    for diff in entries.iter().flat_map(|entry| entry.kind.changed()) {
        match files.iter_mut().find(|file| file.path == diff.path) {
            Some(file) => {
                file.added += diff.added;
                file.removed += diff.removed;
            }
            None => files.push(ChangedFile {
                path: diff.path.clone(),
                added: diff.added,
                removed: diff.removed,
            }),
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::super::chat::{Message as ChatMessage, Scroll};
    use super::super::{Message, update};
    use super::*;
    use crate::agent::{CallId, Event, Spent, Tool, TurnOutcome};
    use crate::speed::Speed;
    use crate::testing::world;

    const THREAD: ThreadId = ThreadId(1);

    /// A thread with nothing said in it.
    fn empty() -> Model {
        let mut model = world();
        let desk = model.threads[&THREAD].desk.clone();
        model.threads.insert(THREAD, Thread::new(THREAD, desk, 0));
        model
    }

    fn tell(model: &mut Model, events: impl IntoIterator<Item = Event>) {
        let thread = model.threads.get_mut(&THREAD).unwrap();
        for event in events {
            thread.apply(3_000, event);
        }
    }

    fn prompt(model: &mut Model) {
        let thread = model.threads.get_mut(&THREAD).unwrap();
        thread.prompted(1_000, "Go".into(), Vec::new());
    }

    fn says(text: &str) -> [Event; 2] {
        [Event::TextChunk(text.into()), Event::TextEnded]
    }

    fn runs(number: u32) -> [Event; 2] {
        let call = CallId(number);
        let tool = Tool::Command {
            line: "make".into(),
        };
        let started = Event::ToolStarted { call, tool };
        [
            started,
            Event::ToolEnded {
                call,
                succeeded: true,
            },
        ]
    }

    fn chat(model: &mut Model, message: ChatMessage) {
        update(model, 3_000, Message::Chat(message));
    }

    /// The rows, as they are drawn: `w` for work, else the entry's number.
    fn drawn(model: &Model) -> String {
        let row = |row| match row {
            Row::Work(first) => format!("w{}", first.0),
            Row::Entry(entry) => entry.0.to_string(),
        };
        let rows: Vec<_> = rows(model, THREAD).into_iter().map(row).collect();
        rows.join(" ")
    }

    #[test]
    fn a_turn_folds_to_its_answer_once_it_ended() {
        let mut model = empty();
        prompt(&mut model);
        tell(&mut model, says("I will look."));
        tell(&mut model, runs(1));
        tell(&mut model, runs(2));
        tell(&mut model, says("Done."));
        tell(&mut model, says("\n    let bye;\n"));
        assert_eq!(drawn(&model), "0 1 2 3 4 5");
        tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
        assert_eq!(drawn(&model), "0 w1 4 5 6");
        assert_eq!(work(&model, THREAD, EntryId(1)).unwrap().steps, 2);
        assert_eq!(answer(&model, THREAD, EntryId(6)), "Done.\n\n    let bye;");

        // The next one, with nothing but an answer.
        prompt(&mut model);
        tell(&mut model, says("Yes."));
        tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
        assert_eq!(drawn(&model), "0 w1 4 5 6 7 8 9");
        assert!(work(&model, THREAD, EntryId(8)).is_none());

        // One the agent began by itself, stopped before it answered: only
        // what it did itself is of it.
        model.threads.get_mut(&THREAD).unwrap().woke(3_000);
        tell(&mut model, runs(3));
        tell(&mut model, [Event::TurnEnded(TurnOutcome::Stopped)]);
        assert_eq!(drawn(&model), "0 w1 4 5 6 7 8 9 w10 11");
        assert_eq!(answer(&model, THREAD, EntryId(11)), "");

        chat(&mut model, ChatMessage::TurnFlipped(THREAD, EntryId(1)));
        assert_eq!(drawn(&model), "0 w1 1 2 3 4 5 6 7 8 9 w10 11");
        chat(&mut model, ChatMessage::TurnFlipped(THREAD, EntryId(1)));
        assert_eq!(drawn(&model), "0 w1 4 5 6 7 8 9 w10 11");
    }

    #[test]
    fn what_the_user_says_while_a_turn_goes_on_stays_and_all_around_it_folds() {
        let mut model = empty();
        prompt(&mut model);
        tell(&mut model, runs(1));
        tell(&mut model, runs(2));
        prompt(&mut model);
        tell(&mut model, runs(3));
        tell(&mut model, says("Done."));
        tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
        assert_eq!(drawn(&model), "0 w1 3 5 6");
        assert_eq!(work(&model, THREAD, EntryId(1)).unwrap().steps, 3);
        chat(&mut model, ChatMessage::TurnFlipped(THREAD, EntryId(1)));
        assert_eq!(drawn(&model), "0 w1 1 2 3 4 5 6");

        // Words alone are no work.
        prompt(&mut model);
        prompt(&mut model);
        tell(&mut model, says("Yes."));
        tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
        assert_eq!(drawn(&model), "0 w1 1 2 3 4 5 6 7 8 9 10");
        assert!(work(&model, THREAD, EntryId(8)).is_none());
    }

    #[test]
    fn a_turn_the_user_reads_in_does_not_fold_from_under_them() {
        let read = |entry| {
            let mut model = empty();
            prompt(&mut model);
            tell(&mut model, runs(1));
            tell(&mut model, runs(2));
            tell(&mut model, says("Done."));
            let row = Row::Entry(EntryId(entry));
            let scroll = Scroll::At { row, offset: 4.0 };
            chat(&mut model, ChatMessage::Scrolled(THREAD, scroll));
            tell(&mut model, [Event::TurnEnded(TurnOutcome::Finished)]);
            model
        };
        assert_eq!(drawn(&read(0)), "0 w1 1 2 3 4", "its work is under that");
        assert_eq!(drawn(&read(2)), "0 w1 1 2 3 4");
        assert_eq!(drawn(&read(3)), "0 w1 3 4");
    }

    #[test]
    fn a_place_in_folded_work_is_the_row_that_tells_of_it() {
        let rows = [
            Row::Entry(EntryId(0)),
            Row::Work(EntryId(1)),
            Row::Entry(EntryId(4)),
        ];
        let of = |row| index_of(&rows, row);
        assert_eq!(of(Row::Entry(EntryId(0))), 0);
        assert_eq!(of(Row::Work(EntryId(1))), 1);
        assert_eq!(of(Row::Entry(EntryId(1))), 1);
        assert_eq!(of(Row::Entry(EntryId(3))), 1);
        assert_eq!(of(Row::Entry(EntryId(4))), 2);
    }

    #[test]
    fn a_turn_is_told_what_all_of_its_requests_took_and_the_next_begins_anew() {
        let mut model = empty();
        let request = Event::Spent(Spent {
            given: 100,
            cached: 80,
            written: 10,
            cost: 0.5,
            speed: Speed::of(10, 100, 40),
        });
        let mut spent = |requests: usize| {
            prompt(&mut model);
            tell(&mut model, vec![request.clone(); requests]);
            tell(&mut model, [Event::TurnEnded(TurnOutcome::Stopped)]);
            let (_, end) = model.threads[&THREAD].conversation.last().unwrap();
            match end.kind {
                EntryKind::TurnEnd { spent, .. } => {
                    let requests = spent.speed.requests();
                    (spent.given, spent.cached, spent.written, requests)
                }
                _ => panic!("the turn ended"),
            }
        };
        assert_eq!(spent(3), (300, 240, 30, 3));
        assert_eq!(spent(1), (100, 80, 10, 1));
    }
}
