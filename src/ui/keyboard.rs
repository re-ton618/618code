//! The keyboard, as something hangs over the window: a press on a cell takes
//! it from the message box, and NSH gives it back to the cell. Here it goes
//! back to the message box, where it was.

use std::cell::Cell;
use std::rc::Rc;

use nsh_core::platform::InputModality;
use nsh_core::prelude::*;

use crate::model::ThreadId;
use crate::shell::{Here, here};

/// The thread whose message box has the keyboard, or had it until the press
/// that opens something. One who went to a cell by the keyboard goes on from
/// there.
fn had(Here { store, window }: Here) -> Option<ThreadId> {
    let by_press = untracked(input_modality) == Some(InputModality::Pointer);
    let wrote = store.wrote(window);
    wrote.filter(|&thread| by_press || store.composer(thread).written.get_untracked())
}

/// Gives the keyboard back once the dialog that is being made is gone, over
/// the cell or the menu it was opened from.
pub(super) fn back_after_dialog() {
    let here = here();
    let had = had(here);
    cleanup(move || {
        if had.is_some() && here.store.wrote(here.window) == had {
            here.store.give_back(here.window);
        }
    });
}

/// Gives the keyboard back as what hangs from a cell closes.
#[derive(Clone)]
pub(super) struct Back {
    here: Here,
    /// The keyboard is in the cell or in what hangs from it.
    within: Rc<Cell<bool>>,
    /// Whose message box had it before that opened.
    had: Rc<Cell<Option<ThreadId>>>,
}

impl Back {
    /// For what is in `around`: the cell, if there is one, and what hangs
    /// from it.
    pub(super) fn new(around: ElementRef) -> Self {
        let back = Self {
            here: here(),
            within: Rc::default(),
            had: Rc::default(),
        };
        let (comes, goes) = (back.within.clone(), back.within.clone());
        around.on_focus_in(move || comes.set(true));
        around.on_focus_out(move || goes.set(false));
        back
    }

    pub(super) fn opens(&self) {
        self.had.set(had(self.here));
    }

    /// It closes. Whatever else took the keyboard by the next frame keeps it:
    /// a dialog, a tab, a field that was pressed.
    pub(super) fn closes(&self) {
        let Some(thread) = self.had.take() else {
            return;
        };
        let Here { store, window } = self.here;
        let within = self.within.clone();
        request_animation_frame(move |_| {
            let is_left = within.get() || !store.has_keyboard(window);
            if is_left && store.wrote(window) == Some(thread) {
                store.focus_composer(thread);
            }
        });
    }
}
