//! Binds the user's keys in a window. What they do is the model's to say
//! ([`crate::model::input`]).

use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;

use super::Here;
use crate::model::input::when;
use crate::model::keybinds::Action;
use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::terminals;

/// Binds the keys for as long as the calling owner lives, again when they
/// change.
pub(super) fn bind(Here { store, window }: Here) {
    let keybinds = store.select(|model| model.settings.keybinds);
    let typed = store.select(move |model| {
        let thread = select::focused(model, window).and_then(Kind::thread);
        let desk = thread.and_then(|thread| model.desk(thread));
        desk.is_some_and(|desk| !desk.draft.text.is_empty())
    });
    // What shows a file has keys of its own, most of them to write with,
    // which it is not for: there the app's come first.
    let in_file =
        store.select(move |model| matches!(select::focused(model, window), Some(Kind::File(_))));
    // Over the workspace, which the other keys work.
    let in_terminal = store.select(move |model| terminals::shown(model, window).is_some());
    effect(move || {
        let (keybinds, typed) = (keybinds.get(), typed.get());
        let in_terminal = in_terminal.get();
        let over_focused = if in_terminal || in_file.get() {
            OverFocused::Always
        } else {
            OverFocused::Pointer
        };
        for &action in Action::ALL {
            let Some(keystroke) = keybinds.keystroke(action) else {
                continue;
            };
            if in_terminal && !terminals::takes(action, keystroke) {
                continue;
            }
            let options = KeyOptions {
                when: if in_terminal {
                    When::Always
                } else {
                    when(keystroke, typed)
                },
                repeat: action.repeats(),
                over_focused,
                ..KeyOptions::default()
            };
            on_key_with(&keystroke.to_string(), options, move |_| {
                store.press(window, action);
            });
        }
    });
}
