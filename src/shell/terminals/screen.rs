//! The screen of a terminal, and the keyboard for it. NSH draws the lines and
//! sends the keys on; what is on them is the store's, so it is all there
//! again as one is shown.

use nsh_base::{TerminalApi, TerminalEvent, TerminalSize, terminal, theme};
use nsh_core::css_font_families;
use nsh_core::element::measure_text;
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;

use super::keys::keys;
use crate::model::keybinds::APPLE;
use crate::model::terminals::{self, TerminalId};
use crate::shell::{Here, here};
use crate::terminals::screen::shared;
use crate::theme::terminal_palette;

/// About as large as this: see [`text_size`].
const TEXT_SIZE: f32 = 12.0;
const LINE_HEIGHT: f32 = 17.0;
const PADDING: f32 = 8.0;
/// Another name for [`COPY`], which the hidden field would take.
const COPY_TOO: &str = "ctrl+insert";
/// As terminals have them, for Ctrl alone with either is the program's.
const COPY: &str = if APPLE { "cmd+c" } else { "ctrl+shift+c" };
const PASTE: &str = if APPLE { "cmd+v" } else { "ctrl+shift+v" };

/// The screen, with the keyboard in it; none of a terminal that is gone.
pub(super) fn screen(id: TerminalId) -> Option<View> {
    let Here { store, .. } = here();
    let held = store.screen(id)?;
    provide_context(shared(&held));
    let shows = component_ref::<nsh_base::Terminal>();
    let focus = move || {
        request_animation_frame(move |_| {
            if let Some(shows) = shows.api::<TerminalApi>() {
                shows.focus();
            }
        });
    };
    focus();

    // What is selected takes the keyboard, and again as its lines change:
    // the program is to have it back. Typing lets go of the selection.
    let lines = element_ref();
    let selected = stored(String::new());
    let is_selected = move || selected.with(|text| !text.is_empty());
    let written = store.written(id);
    effect(move || {
        written.get();
        if let Some(shows) = shows.api::<TerminalApi>() {
            // It has it already, and is told to look.
            shows.write_bytes(&[]);
        }
        if is_selected() {
            focus();
        }
    });
    let typed = move |typed: &str| {
        if is_selected() {
            lines.clear_selection();
        }
        store.type_into(id, typed);
    };

    let options = KeyOptions {
        when: When::Always,
        over_focused: OverFocused::Always,
        ..KeyOptions::default()
    };
    // The app's own come first, then these, then the program's.
    let keybinds = store.select(|model| model.settings.keybinds);
    effect(move || {
        let keybinds = keybinds.get();
        for (keystroke, sends) in keys() {
            let name = keystroke.to_string();
            let is_ours = [COPY, COPY_TOO, PASTE].contains(&name.as_str());
            if is_ours || terminals::is_taken(&keybinds, keystroke) {
                continue;
            }
            let options = KeyOptions {
                repeat: true,
                ..options
            };
            on_key_with(&name, options, move |_| {
                if !sends.is_empty() {
                    typed(&sends);
                }
            });
        }
    });
    for keys in [COPY, COPY_TOO] {
        on_key_with(keys, options, move |_| {
            if is_selected() {
                drop(set_clipboard_text(selected.get()));
            }
        });
    }
    on_key_with(PASTE, options, move |_| {
        let held = held.clone();
        spawn(async move {
            let text = clipboard_text().await;
            let pasted = held.borrow().pasted(&text);
            typed(&pasted);
        });
    });

    Some(
        view()
            .flex_1()
            .min_h(px(0.0))
            .p(px(PADDING))
            .element_ref(&lines)
            .selectable(true)
            .on_mouse_up(move |_: &MouseEvent| focus())
            .on_text_selection_change(move |event: &TextSelectionEvent| {
                selected.replace(event.text.clone());
            })
            .child(
                terminal()
                    .component_ref(&shows)
                    .accessibility_label("Terminal")
                    .palette(|| Some(terminal_palette()))
                    .font_size(text_size)
                    .line_height(px(LINE_HEIGHT))
                    .on_data(move |data: &SharedString| typed(data))
                    .on_resize(move |event: &TerminalEvent| {
                        if let TerminalEvent::Resize(cols, rows) = *event {
                            let cells = |of| u16::try_from(of).unwrap_or(u16::MAX);
                            store.resize_terminal(id, TerminalSize::new(cells(cols), cells(rows)));
                        }
                    })
                    .flex_1(),
            ),
    )
}

/// The size whose characters are a whole number of points wide. What draws
/// the lines measures one that is no letter by itself, and Linux rounds that
/// up: a frame of many of them would come out too short. A hair under it, as
/// the sum may be over.
fn text_size() -> Points {
    let family = theme().font_mono.clone();
    let family = family.unwrap_or_else(|| "monospace".into());
    let ten = measure_text(
        &format!("100px {}", css_font_families(&family)),
        "0000000000",
    );
    let share = ten.0 / 1_000.0;
    if share <= 0.0 {
        return px(TEXT_SIZE);
    }
    px((TEXT_SIZE * share).round().max(1.0) / share * 0.999_9)
}
