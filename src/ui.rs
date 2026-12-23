//! The app's styled controls: every screen draws with these, never with
//! `nsh_base`'s unstyled parts directly.
//!
//! The controls are 618 cells: borderless, as tall as their bar, filling
//! the whole cell on hover (`background`) and press (`border`). Lines are
//! the cells' own edges, drawn by whoever owns the seam.

mod icons;
mod menus;
mod panel;
mod popup;
mod rows;
mod scrollbar;

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

pub(crate) use icons::Icon;
pub(crate) use menus::{
    MenuRows, bar_menu, bar_menu_above, menu_choice, menu_divider, menu_row, menu_title,
    subject_menu,
};
pub(crate) use panel::window_panel;
pub(crate) use popup::{Popup, bar_popup};
pub(crate) use rows::{
    ROW_HEIGHT, accent_button, button, cells, choice, edged, label_column_row, section_title,
};
pub(crate) use scrollbar::use_app_scrollbars;

use crate::theme as tokens;

/// The text of a strip.
const STRIP_TEXT_SIZE: f32 = 11.0;
/// A strip's inset: 10 across, 5 down.
const STRIP_PADDING_X: f32 = 10.0;
const STRIP_PADDING_Y: f32 = 5.0;
/// A fitted label cell's inset in a bar.
const LABEL_CELL_PADDING: f32 = 12.0;
/// The text of a label cell in a bar.
const LABEL_CELL_TEXT_SIZE: f32 = 12.0;
/// An uppercase tag: the title of a column, a section or a list.
const TAG_TEXT_SIZE: f32 = 10.0;
const TAG_LETTER_SPACING: f32 = 0.8;
/// The track of a line of progress.
const PROGRESS_HEIGHT: f32 = 3.0;
/// The tint of a text field's selection: 35% of the accent.
const SELECTION_TINT: f32 = 0.35;
/// A tooltip: at most 420 wide, inset 6 across and 4 down, 10pt.
const HINT_MAX_WIDTH: f32 = 420.0;
const HINT_PADDING_X: f32 = 6.0;
const HINT_PADDING_Y: f32 = 4.0;
const HINT_TEXT_SIZE: f32 = 10.0;

/// The colors of a [`chrome_button`]: muted at rest, then on hover…
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    /// …the text color.
    Quiet,
    /// The accent color at rest and on hover.
    Accent,
    /// …the destructive color (close, remove).
    Danger,
    /// …the warning color (the minimize button).
    Warning,
    /// …the success color (the maximize button).
    Success,
}

/// What everything that is pressed does: it fills with the role `$hover`
/// under the pointer and with `border` while pressed, and has a ring while
/// the keyboard is on it. A macro, as views and components take state styles
/// through different traits.
macro_rules! pressable {
    ($element:expr, $hover:ident) => {
        $element
            .transition_colors()
            .hover(|s| s.bg(move || nsh_base::theme().$hover))
            .active(|s| s.bg(move || nsh_base::theme().border))
            .focus_visible(|s| {
                s.outline(px(1.0))
                    .outline_color(move || nsh_base::theme().ring)
            })
    };
}
pub(crate) use pressable;

/// The bars' cell look: as tall as its bar, what is in it in the middle.
macro_rules! bar_cell {
    ($element:expr) => {
        pressable!(
            $element
                .group()
                .h_full()
                .flex_row()
                .items_center()
                .justify_center()
                .flex_shrink_0(),
            background
        )
    };
}

/// A square, borderless cell of a bar or a header, showing `icon`. The
/// caller sets its width and its edge.
pub(crate) fn chrome_button(
    icon: Icon,
    icon_size: f32,
    label: &'static str,
    tone: Tone,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    bar_cell!(nsh_base::button())
        .accessibility_label(label)
        .on_press(on_press)
        .child(glyph(icon, icon_size, tone))
}

/// A [`chrome_button`]'s look with no press of its own: the trigger of a
/// menu or a popover, or a window button the platform presses.
pub(crate) fn chrome_glyph(icon: Icon, icon_size: f32, label: &'static str, tone: Tone) -> View {
    chrome_cell(label).child(glyph(icon, icon_size, tone))
}

/// A fitted label cell of a bar: 12pt muted text, inset 12.
pub(crate) fn chrome_text_button(
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    label_cell(label, cell_label(label), on_press)
}

/// A [`chrome_text_button`] in the accent, semibold: the action a prompt
/// is for.
pub(crate) fn chrome_accent_button(
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let says = text(label)
        .text_size(px(LABEL_CELL_TEXT_SIZE))
        .number_of_lines(1)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().primary);
    label_cell(label, says, on_press)
}

fn label_cell(label: &'static str, says: Text, on_press: impl Fn() + 'static) -> ButtonElement {
    bar_cell!(nsh_base::button())
        .px(px(LABEL_CELL_PADDING))
        .accessibility_label(label)
        .on_press(on_press)
        .child(says)
}

/// A [`chrome_text_button`]'s look with no press of its own: the trigger
/// of a menu.
pub(crate) fn chrome_text_glyph(label: &'static str) -> View {
    chrome_cell(label)
        .px(px(LABEL_CELL_PADDING))
        .child(cell_label(label))
}

/// A cell of a bar with nothing in it yet, nor a press of its own: for a
/// trigger whose content is its own. The caller sets its width and its
/// edge.
pub(crate) fn chrome_cell(label: impl IntoReactive<SharedString>) -> View {
    bar_cell!(view())
        .role(AccessibilityRole::Button)
        .label(label)
}

/// What a label cell of a bar says.
pub(crate) fn cell_label(label: &'static str) -> Text {
    text(label)
        .text_size(px(LABEL_CELL_TEXT_SIZE))
        .number_of_lines(1)
        .text_color(move || theme().muted_foreground)
        .group_hover(|s| s.text_color(move || theme().foreground))
}

/// An icon in the colors of `tone`, in a cell that is a `group`.
pub(crate) fn glyph(icon: Icon, size: f32, tone: Tone) -> Svg {
    icon.view(size)
        .text_color(move || match tone {
            Tone::Accent => theme().primary,
            Tone::Quiet | Tone::Danger | Tone::Warning | Tone::Success => theme().muted_foreground,
        })
        .group_hover(move |s| match tone {
            Tone::Accent => s,
            Tone::Quiet => s.text_color(move || theme().foreground),
            Tone::Danger => s.text_color(move || theme().destructive),
            Tone::Warning => s.text_color(tokens::warning),
            Tone::Success => s.text_color(tokens::success),
        })
}

/// A small, semibold caption (times, counts).
pub(crate) fn caption(value: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(value)
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .number_of_lines(1)
}

/// A quiet tag; what it `says` is in uppercase already.
pub(crate) fn tag(says: impl IntoReactive<SharedString>) -> Text {
    caption(says, TAG_TEXT_SIZE)
        .letter_spacing(AbsoluteLength::from(px(TAG_LETTER_SPACING)))
        .text_color(move || theme().muted_foreground)
}

/// A line that is filled as far as `share`, from 0 to 1: in the accent, or
/// the warning's color where that is `nearly` all.
pub(crate) fn progress(share: Memo<f32>, nearly: Memo<bool>) -> View {
    view()
        .w_full()
        .h(px(PROGRESS_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().border)
        .role(AccessibilityRole::Progressbar)
        .child(
            view()
                .h_full()
                .w(move || relative(share.get().clamp(0.0, 1.0)))
                .bg(move || {
                    if nearly.get() {
                        tokens::warning()
                    } else {
                        theme().primary
                    }
                }),
        )
}

/// The color of a text field's selection: a tint of the accent over
/// `over`, the background the field is on.
pub(crate) fn selection(over: AdaptiveColor) -> Hsla {
    color(over).blend(color(theme().primary.opacity(SELECTION_TINT)))
}

/// A plain message strip: a full-width block that says one thing, in
/// muted 11pt text. The caller gives it the stack's line.
pub(crate) fn strip(said: impl IntoReactive<SharedString>) -> View {
    message(said, || theme().muted_foreground)
}

/// A [`strip`] for what needs a look: a tint of `warning`, its text in it.
pub(crate) fn warning_strip(said: impl IntoReactive<SharedString>) -> View {
    message(said, tokens::warning).bg(tokens::warning_tint)
}

fn message(
    said: impl IntoReactive<SharedString>,
    color: impl Fn() -> AdaptiveColor + 'static,
) -> View {
    view()
        .w_full()
        .flex_shrink_0()
        .px(px(STRIP_PADDING_X))
        .py(px(STRIP_PADDING_Y))
        .role(AccessibilityRole::Text)
        .child(
            text(said)
                .text_size(px(STRIP_TEXT_SIZE))
                .line_height(nsh_core::LineHeight::Multiple(1.5))
                .text_color(color),
        )
}

/// A tooltip: what an element's `.tooltip(..)` shows, as the full text of
/// something cut short. A `popover` box with its line, 10pt text.
pub(crate) fn hint(said: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .max_w(px(HINT_MAX_WIDTH))
        .px(px(HINT_PADDING_X))
        .py(px(HINT_PADDING_Y))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(said)
                .text_size(px(HINT_TEXT_SIZE))
                .text_color(move || theme().popover_foreground),
        )
        .into_element()
}
