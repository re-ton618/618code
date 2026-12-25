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

const PATH_WIDTH: f32 = 84.0;
const COPIED_SHOWN: Duration = Duration::from_millis(1600);

/// Copies what `copies` gives as it is pressed, and says so for a moment.
/// `label` tells what that is to who cannot see it.
pub(super) fn copy_cell(
    label: &'static str,
    copies: impl Fn() -> String + 'static,
) -> ButtonElement {
    copying(label, "Copy", copies).w(px(width()))
}

/// The same for the path of what is shown.
pub(in crate::shell) fn copy_path_cell(copies: impl Fn() -> String + 'static) -> ButtonElement {
    copying("Copy path", "Copy path", copies).w(px(PATH_WIDTH))
}

fn copying(
    label: &'static str,
    says: &'static str,
    copies: impl Fn() -> String + 'static,
) -> ButtonElement {
    let (copied, copy) = copier(copies);
    let says = text(move || if copied.get() { "Copied" } else { says });
    cell(label, says, copy)
}

/// What copies that, and whether it just did.
pub(in crate::shell) fn copier(
    copies: impl Fn() -> String + 'static,
) -> (Memo<bool>, impl Fn() + 'static) {
    let times = signal(0u32);
    let copy = move || {
        drop(set_clipboard_text(copies()));
        times.update(|times| *times += 1);
        set_timeout(COPIED_SHOWN, move || times.update(|times| *times -= 1));
    };
    (computed(move || times.get() > 0), copy)
}

/// A cell beside that one, as it looks.
pub(in crate::shell) fn bar_text_cell(
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    cell(label, text(label), on_press).w(px(PATH_WIDTH))
}

fn cell(label: &'static str, says: Text, on_press: impl Fn() + 'static) -> ButtonElement {
    let cell = button()
        .group()
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_l_1()
        .border_color(move || theme().border);
    pressable!(cell, background)
        .accessibility_label(label)
        .on_press(on_press)
        .child(
            says.text_size(px(text_size()))
                .text_color(move || theme().muted_foreground)
                .group_hover(|s| s.text_color(move || theme().foreground)),
        )
}
