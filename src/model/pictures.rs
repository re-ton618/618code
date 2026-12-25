//! The picture of an answer that is open large over a window. What pictures
//! there are is looked up as they are drawn ([`crate::store`]).

use nsh_core::prelude::SharedString;

use super::{Model, Outcome, Reach, WindowId};

#[derive(Debug, Default)]
pub(crate) struct State {
    large: Option<(WindowId, Large)>,
}

/// A picture as it is open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Large {
    pub(crate) file: SharedString,
    /// In pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// What it shows, as the agent says.
    pub(crate) says: SharedString,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// One was pressed in this window.
    Opened(WindowId, Large),
    Closed,
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    model.pictures.large = match message {
        Message::Opened(window, large) => Some((window, large)),
        Message::Closed => None,
    };
    Reach::Model.into()
}

impl State {
    /// The window closes.
    pub(super) fn leave(&mut self, window: WindowId) {
        self.large.take_if(|(of, _)| *of == window);
    }

    /// All of them do.
    pub(super) fn leave_all(&mut self) {
        self.large = None;
    }
}

/// The one that is open over the window.
pub(crate) fn large(model: &Model, window: WindowId) -> Option<Large> {
    let (of, large) = model.pictures.large.as_ref()?;
    (*of == window).then(|| large.clone())
}
