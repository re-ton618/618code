//! The cell that copies something the agent wrote, at the end of the row it
//! is in.

use std::time::Duration;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use crate::shell::phone;
use crate::ui::pressable;

/// "Copied" fits: the cell stands still as it says so.
fn width() -> f32 {
    phone::size(60.0, 72.0)
}

fn text_size() -> f32 {
    phone::size(10.0, 13.0)
}

const COPIED_SHOWN: Duration = Duration::from_millis(1600);

/// Copies what `copies` gives as it is pressed, and says so for a moment.
/// `label` tells what that is to who cannot see it.
pub(super) fn copy_cell(
    label: &'static str,
    copies: impl Fn() -> String + 'static,
) -> ButtonElement {
    let copied = signal(0u32);
    let copy = move || {
        drop(set_clipboard_text(copies()));
        copied.update(|times| *times += 1);
        set_timeout(COPIED_SHOWN, move || copied.update(|times| *times -= 1));
    };
    let cell = button()
        .group()
        .w(px(width()))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_l_1()
        .border_color(move || theme().border);
    pressable!(cell, background)
        .accessibility_label(label)
        .on_press(copy)
        .child(
            text(move || if copied.get() > 0 { "Copied" } else { "Copy" })
                .text_size(px(text_size()))
                .text_color(move || theme().muted_foreground)
                .group_hover(|s| s.text_color(move || theme().foreground)),
        )
}
