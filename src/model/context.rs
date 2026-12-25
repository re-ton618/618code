//! What fills the model's context in a thread. Only its agent knows, and it is
//! asked as the user opens the panel that tells of it, and not again until the
//! next time: the panel tells how it was then.

use nsh_core::prelude::SharedString;

use super::threads::order;
use super::{Model, Outcome, Reach, ThreadId, catalog};
use crate::agent::{Ability, Command, ContextParts};

/// What is known of it in a thread.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Filled {
    /// Nobody asked, or the agent did not answer yet.
    #[default]
    Asked,
    Told {
        parts: ContextParts,
        /// The tokens the bar told of then.
        bar: u32,
    },
    /// The agent could not tell, and why.
    Unknown(SharedString),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Message {
    /// The user opened the panel of this thread.
    Opened(ThreadId),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    let Message::Opened(id) = message;
    if !can_tell(model, id) {
        return Reach::Nothing.into();
    }
    let Some(setup) = model.runs_as(id) else {
        return Reach::Nothing.into();
    };
    if let Some(thread) = model.threads.get_mut(&id) {
        thread.runs_with = Some((setup.permission, setup.limits));
        thread.filled = Filled::Asked;
    }
    vec![order(id, Command::TellContext(setup))].into()
}

impl super::Thread {
    /// Takes in the agent's answer. The bar goes on to tell what the last
    /// request took: to look at it changes nothing.
    pub(super) fn context_told(&mut self, told: Result<ContextParts, SharedString>) {
        let bar = self.context_used;
        self.filled = match told {
            Ok(parts) => Filled::Told { parts, bar },
            Err(why) => Filled::Unknown(why),
        };
    }
}

// Selects.

/// Whether the thread's agent can tell of it.
pub(crate) fn can_tell(model: &Model, id: ThreadId) -> bool {
    let agent = model.desk(id).map(|desk| desk.setup.agent);
    agent.is_some_and(|agent| agent.can(Ability::ContextParts))
}

pub(crate) fn filled(model: &Model, id: ThreadId) -> Filled {
    let thread = model.threads.get(&id);
    thread.map(|of| of.filled.clone()).unwrap_or_default()
}

/// Why the bar tells another share than the agent did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Differs {
    /// The bar counts against the room of the model that is chosen for the next
    /// message, which is this much. The agent runs another one still.
    Room(u32),
    /// The thread went on since.
    WentOn,
    /// The bar has this share, in percent: the agent counts in another way
    /// ([`ContextParts::counts`]).
    Counted(u32),
}

/// None where both tell the same, in whole percents as the bar does.
pub(crate) fn differs(model: &Model, id: ThreadId) -> Option<Differs> {
    let thread = model.threads.get(&id)?;
    let Filled::Told { parts, bar } = &thread.filled else {
        return None;
    };
    let setup = &thread.desk.setup;
    let room = catalog::offered(model, setup.agent, &setup.model)?.context;
    let percent = |used: u32, room: u32| (used as f32 * 100.0 / room.max(1) as f32).round() as u32;
    let shows = percent(thread.context_used, room);
    if shows == percent(parts.used(), parts.room) {
        None
    } else if room != parts.room {
        Some(Differs::Room(room))
    } else if thread.context_used != *bar {
        Some(Differs::WentOn)
    } else {
        Some(Differs::Counted(shows))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Effect, Message as ModelMessage, Status, update};
    use super::*;
    use crate::agent::{Agent, Event, Permission, Report};
    use crate::testing::world;

    const THREAD: ThreadId = ThreadId(1);

    /// One whose thread takes `used` tokens of the room of its model, which it
    /// returns too.
    fn using(used: u32) -> (Model, u32) {
        let mut model = world();
        let thread = model.threads.get_mut(&THREAD).unwrap();
        (thread.context_used, thread.status) = (used, Status::Idle);
        let setup = &model.threads[&THREAD].desk.setup;
        let room = catalog::offered(&model, setup.agent, &setup.model).unwrap();
        let room = room.context;
        (model, room)
    }

    fn open(model: &mut Model) -> Vec<Effect> {
        update(model, 0, ModelMessage::Context(Message::Opened(THREAD))).effects
    }

    /// The agent tells that `used` tokens of `room` are.
    fn tell(model: &mut Model, room: u32, used: u32) {
        let event = Event::ContextTold(Ok(ContextParts {
            room,
            parts: vec![("Tools".into(), 6_000), ("Messages".into(), used - 6_000)],
            ..ContextParts::default()
        }));
        let report = Report {
            thread: THREAD,
            at: 9_000,
            event,
        };
        update(model, 9_000, ModelMessage::Agents(vec![report]));
    }

    #[test]
    fn it_is_asked_with_what_the_thread_runs_with_and_changes_nothing_of_it() {
        let (mut model, room) = using(20_000);
        let thread = model.threads.get_mut(&THREAD).unwrap();
        thread.runs_with = Some((Permission::Ask, crate::agent::Limits::default()));
        thread.desk.setup.permission = Permission::Full;
        let changed_at = thread.changed_at;
        let effects = open(&mut model);
        let asked = effects.iter().find_map(|effect| match effect {
            Effect::Order(order) => match &order.command {
                Command::TellContext(setup) => Some(setup.permission),
                _ => None,
            },
            _ => None,
        });
        // Another permission would end what runs.
        assert_eq!(asked, Some(Permission::Ask));

        // It is told at rest too, and is no news of the thread.
        tell(&mut model, room, 19_900);
        let thread = &model.threads[&THREAD];
        assert_eq!(
            (thread.context_used, thread.changed_at),
            (20_000, changed_at)
        );
        assert!(matches!(filled(&model, THREAD), Filled::Told { .. }));
        assert_eq!(differs(&model, THREAD), None);
        open(&mut model);
        assert_eq!(filled(&model, THREAD), Filled::Asked, "not as it was");
    }

    #[test]
    fn why_the_bar_tells_another_share_is_known() {
        let (mut model, room) = using(20_000);
        assert_eq!(room, 200_000);
        tell(&mut model, room, 14_000);
        assert_eq!(differs(&model, THREAD), Some(Differs::Counted(10)));
        model.threads.get_mut(&THREAD).unwrap().context_used = 30_000;
        assert_eq!(differs(&model, THREAD), Some(Differs::WentOn));

        // Another model was chosen, and nothing said to it yet.
        tell(&mut model, room / 2, 30_000);
        assert_eq!(differs(&model, THREAD), Some(Differs::Room(room)));
    }

    #[test]
    fn an_agent_that_cannot_tell_is_not_asked() {
        let mut model = world();
        model.threads.get_mut(&THREAD).unwrap().desk.setup.agent = Agent::Pi;
        let asks = |effect: &Effect| matches!(effect, Effect::Order(_));
        assert!(!open(&mut model).iter().any(asks));
    }
}
