//! What it is to the model that the system's clock was set anew.
//!
//! Its times are since the app started, by a clock of the app's own
//! ([`crate::clock`]): what happens while it runs stays where it is. But what
//! was told by the system's clock is as far from the start as that one says:
//! what was before the app ran, when a limit starts over, and the times that
//! an agent gave to messages, by which it is known what was typed there.
//!
//! Until when a thread is snoozed ([`super::aside`]) is kept in the system's
//! time itself, as it is a time of day: it stays that as the clock is set.

use super::{Millis, Model, Outcome};

impl Model {
    /// The system's clock was set `by` this much later.
    pub(super) fn clock_set(&mut self, now: Millis, by: Millis) -> Outcome {
        if self.computer.is_some() {
            self.computers_clock_set(now, by);
            return Vec::new().into();
        }
        for thread in self.threads.values_mut() {
            thread.changed_at = moved(thread.changed_at, by);
            thread.aside_at = moved(thread.aside_at, by);
            thread.conversation.clock_set(by);
            let typed = std::mem::take(&mut thread.typed);
            thread.typed = typed.into_iter().map(|(at, of)| (at - by, of)).collect();
            for sent in &mut thread.typed_again {
                *sent = sent.moved(-by);
            }
            let steered = thread.steered.iter_mut().map(|of| &mut of.told_at);
            let began = thread.began_with.iter_mut().map(|(at, _)| at);
            for sent in steered.chain(began) {
                *sent -= by;
            }
            for ended in &mut thread.limited {
                *ended -= by;
            }
            for (at, _) in &mut thread.passed_on {
                *at = moved(*at, by);
            }
        }
        self.capri.talk.clock_set(by);
        self.last_turns.clock_set(by);
        self.offers.clock_set(by);
        Vec::new().into()
    }
}

/// Where `at` is after that. What was before the app started stays before
/// it: waits are counted from the last change of a thread, and none is to
/// come.
pub(super) fn moved(at: Millis, by: Millis) -> Millis {
    if at < 0 { (at - by).min(-1) } else { at }
}

#[cfg(test)]
mod tests {
    use super::super::capri::talk::Talk;
    use super::super::{Message, ThreadId, update};
    use crate::agent::{Event, Past, TurnOutcome};
    use crate::testing::world;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn what_the_systems_clock_told_moves_and_what_happens_here_does_not() {
        let mut model = world();
        let id = ThreadId(1);
        let resets_at = model.offers.usage[0].windows[0].resets_at.unwrap();
        let desk = model.threads[&id].desk.clone();
        let mut thread = super::super::Thread::new(id, desk, -3 * HOUR);
        thread.typed.insert(-3 * HOUR, "/fix it".into());
        thread.typed.insert(HOUR, "/fix that".into());
        thread.remember(Ok(vec![
            Past::Prompt {
                at: -3 * HOUR,
                text: "Fix it.".into(),
            },
            Past::Event {
                at: -2 * HOUR,
                event: Event::TurnEnded(TurnOutcome::Finished),
            },
        ]));
        thread.prompted(5_000, "Go on".into(), Vec::new());
        thread.changed_at = -2 * HOUR;
        model.threads.insert(id, thread);

        let times = |model: &crate::model::Model| {
            let thread = &model.threads[&id];
            let entries = thread.conversation.iter().map(|(_, entry)| entry.at);
            let typed = thread.typed.keys().copied();
            (
                entries.collect::<Vec<_>>(),
                typed.collect::<Vec<_>>(),
                thread.changed_at,
                model.offers.usage[0].windows[0].resets_at,
            )
        };
        // What she said in another run.
        let saved = r#"{"entries":[{"at":0,"said":"All quiet."}]}"#;
        let saved = serde_json::from_str(saved).unwrap();
        model.capri.talk = Talk::restored(saved, 5 * HOUR);
        let said = |model: &crate::model::Model| model.capri.talk.row(0).unwrap().entry.at;
        update(&mut model, 6_000, Message::ClockSet(HOUR));
        assert_eq!(said(&model), -6 * HOUR);
        assert_eq!(
            times(&model),
            (
                vec![-4 * HOUR, -3 * HOUR, 5_000],
                vec![-4 * HOUR, 0],
                -3 * HOUR,
                Some(resets_at - HOUR),
            )
        );
        // Far back: nothing that was is to come.
        update(&mut model, 7_000, Message::ClockSet(-9 * HOUR));
        let (entries, _, changed_at, resets_at_now) = times(&model);
        assert_eq!((entries, changed_at), (vec![-1, -1, 5_000], -1));
        assert_eq!(resets_at_now, Some(resets_at + 8 * HOUR));
    }
}
