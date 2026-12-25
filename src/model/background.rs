//! The app without a window: as the main one closes, all of them go and the
//! app goes on, unless the user set it otherwise or nothing could bring it
//! back. The windows are kept as
//! they were and are made anew as something is to be in front again: the
//! tray's icon, a later start of the app, or whatever else brings a window
//! there ([`super::update`]).
//!
//! And quitting, which stops the agents: it asks first while any of them is
//! in a turn.

use super::settings::WhenClosed;
use super::{Effect, Millis, Model, Outcome, Reach, Status, WindowId, phones, subagents};

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The windows are closed, and the app goes on.
    pub(super) away: bool,
    /// No later start of the app can reach this one: without a window it
    /// could not be had back.
    pub(crate) unreached: bool,
    /// What the user is asked, and in which window.
    asks: Option<(WindowId, Asks)>,
}

/// What the user is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    /// The main window is to close: whether the app goes on.
    Closing,
    /// The app is to quit, and agents are at work.
    Quitting,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The main window is to close.
    Closing,
    /// The app is to quit: by the menu of this window, or by what is of none.
    Quitting(Option<WindowId>),
    /// The windows are to be there, and in front.
    Opening,
    /// The same, with a new thread in the main one.
    NewThread,
    /// What the user said to what they were asked.
    Answered(Choice),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Nothing is to happen.
    Stay,
    /// The windows close, and the app goes on.
    GoOn,
    Quit,
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Closing if model.background.unreached => model.quit(Some(WindowId::MAIN)),
        Message::Closing => match model.settings.when_closed {
            WhenClosed::GoOn => model.leave(),
            WhenClosed::Ask => {
                model.background.asks = Some((WindowId::MAIN, Asks::Closing));
                Vec::new()
            }
            WhenClosed::Quit => model.quit(Some(WindowId::MAIN)),
        },
        Message::Quitting(window) => model.quit(window),
        Message::Opening => vec![Effect::FocusWindow(WindowId::MAIN)],
        Message::NewThread => {
            let mut effects = vec![Effect::FocusWindow(WindowId::MAIN)];
            effects.extend(model.start(now, WindowId::MAIN, None, None));
            effects
        }
        Message::Answered(choice) => {
            if model.background.asks.take().is_none() {
                return Reach::Nothing.into();
            }
            match choice {
                Choice::Stay => Vec::new(),
                Choice::GoOn => model.leave(),
                Choice::Quit => vec![Effect::Quit],
            }
        }
    }
    .into()
}

impl Model {
    /// The windows close, and the app goes on without them.
    fn leave(&mut self) -> Vec<Effect> {
        self.background.away = true;
        self.background.asks = None;
        self.opening = None;
        self.pictures.leave_all();
        self.windows.has_keyboard(None);
        self.terminals.leave_all();
        // Nobody would see that the microphone is open. What was said goes
        // in its draft.
        self.end_dictation()
    }

    /// Quits, or asks first: in `window` or, without one, in the one the
    /// user is in.
    fn quit(&mut self, window: Option<WindowId>) -> Vec<Effect> {
        if at_work(self) == 0 {
            return vec![Effect::Quit];
        }
        let window = window.or(self.windows.focused());
        let asks = window.unwrap_or(WindowId::MAIN);
        self.background.asks = Some((asks, Asks::Quitting));
        match window {
            Some(_) => Vec::new(),
            None => vec![Effect::FocusWindow(asks)],
        }
    }

    /// Something is to be in front: the windows are there again.
    pub(super) fn come_back(&mut self) {
        self.background.away = false;
    }
}

// Selects.

/// The windows that are open.
pub(crate) fn windows(model: &Model) -> Vec<WindowId> {
    if model.background.away {
        return Vec::new();
    }
    model.windows.iter().map(|window| window.id).collect()
}

/// What is asked in the window.
pub(crate) fn asks(model: &Model, window: WindowId) -> Option<Asks> {
    let (of, asks) = model.background.asks?;
    (of == window).then_some(asks)
}

/// How many of the user's threads quitting would cut short: those in a
/// turn, whether or not that waits for the user, and those whose subagents
/// are in one.
pub(crate) fn at_work(model: &Model) -> usize {
    let threads = model.threads.values();
    let in_turn = threads.filter(|thread| thread.status.in_turn());
    let mut own: Vec<_> = in_turn
        .map(|thread| subagents::top(model, thread.id))
        .collect();
    own.sort_unstable();
    own.dedup();
    own.len()
}

/// Whether the computer is to stay awake: an agent works, or the user may come
/// in from a phone. An agent that waits for the user does not work, and may do
/// so all night.
pub(crate) fn keeps_awake(model: &Model) -> bool {
    let mut threads = model.threads.values();
    model.settings.stay_awake && threads.any(|thread| thread.status == Status::Running)
        || model.settings.phones.awake && phones::may_come(model).any
}
