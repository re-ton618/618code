//! The keyboard, as something hangs over the window: a press on a cell takes
//! it from the field one types in, and NSH gives it back to the cell. Here it
//! goes back to the field that had it last, if that is in sight, and else
//! nowhere.

use std::cell::Cell;
use std::rc::Rc;

use nsh_core::platform::InputModality;
use nsh_core::prelude::*;

use crate::model::tabs::Kind;
use crate::shell::{Here, here};
use crate::store::Typed;

/// A field of a tab or the search, which tells as it gets the keyboard and
/// as it loses it.
#[derive(Clone, Copy)]
pub(crate) struct Typing {
    here: Here,
    typed: Typed,
}

impl Typing {
    pub(crate) fn new(field: ElementRef) -> Self {
        Self::of(field, None)
    }

    /// Of a field that shows its `text` in another way once it is left: it is
    /// as it was typed when the field gets the keyboard back.
    pub(crate) fn of(field: ElementRef, text: impl Into<Option<Signal<String>>>) -> Self {
        let tab = use_context::<Kind>();
        Self {
            here: here(),
            typed: Typed {
                tab,
                field,
                text: text.into(),
                caret: stored(None),
                left: stored(None),
            },
        }
    }

    pub(crate) fn begins(self) {
        let Here { store, window } = self.here;
        self.typed.left.replace(None);
        store.types(window, Some(self.typed));
    }

    pub(crate) fn selects(self, to: &Selection) {
        self.typed.caret.replace(Some(to.end));
    }

    pub(crate) fn ends(self) {
        let Here { store, window } = self.here;
        let Typed {
            text, caret, left, ..
        } = self.typed;
        let text = text.map(|text| text.get_untracked()).unwrap_or_default();
        left.replace(caret.get().map(|caret| (text, caret)));
        store.typed(window, self.typed);
    }
}

/// The field that has the keyboard, or had it until the press that opens
/// something. One who went to a cell by the keyboard goes on from there.
fn had(Here { store, window }: Here) -> Option<Typed> {
    let by_press = untracked(input_modality) == Some(InputModality::Pointer);
    let typed = store.field_in_sight(window);
    typed.filter(|_| by_press || store.is_typed_in(window))
}

/// Gives the keyboard back once the dialog that is being made is gone, over
/// the cell or the menu it was opened from.
pub(super) fn back_after_dialog() {
    let here = here();
    if let Some(had) = had(here) {
        cleanup(move || here.store.give_back_to(here.window, had, || true));
    }
}

/// Gives the keyboard back as what hangs from a cell closes.
#[derive(Clone)]
pub(super) struct Back {
    here: Here,
    /// The keyboard is in the cell or in what hangs from it.
    within: Rc<Cell<bool>>,
    /// The field that had it before that opened.
    had: Rc<Cell<Option<Typed>>>,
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

    /// Takes and gives it as `open` says.
    pub(super) fn follows(self, open: impl Fn() -> bool + 'static) {
        let was_open = Cell::new(false);
        effect(move || {
            let open = open();
            if was_open.replace(open) == open {
                return;
            }
            untracked(|| {
                if open {
                    self.opens();
                } else {
                    self.closes();
                }
            });
        });
    }

    fn opens(&self) {
        self.had.set(had(self.here));
    }

    /// It closes. Whatever else took the keyboard by the next frame keeps it:
    /// a dialog, a tab, a field that was pressed.
    fn closes(&self) {
        let Some(had) = self.had.take() else {
            return;
        };
        let Here { store, window } = self.here;
        let within = self.within.clone();
        store.give_back_to(window, had, move || {
            within.get() || !store.has_keyboard(window)
        });
    }
}
