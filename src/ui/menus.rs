//! The app's menus: a `popover` panel with one line around it, of rows
//! that fill on hover as the bars' cells do.

use nsh_base::{
    ContextMenuElement, MenuEvent, MenuItemElement, MenuSeparatorElement, SubmenuElement,
    context_menu, menu, menu_item, menu_separator, submenu, theme,
};
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

use super::keyboard::Back;
use super::{Icon, tag};
use crate::theme as tokens;

/// A menu row, and the menu's inset above and below its rows.
const ROW_HEIGHT: f32 = 30.0;
const ROW_PADDING: f32 = 10.0;
const ROW_TEXT_SIZE: f32 = 11.0;
const CHEVRON_SIZE: f32 = 10.0;
const TITLE_HEIGHT: f32 = 24.0;
const TITLE_TEXT_SIZE: f32 = 9.0;
const MENU_PADDING: f32 = 4.0;
const MENU_WIDTH: f32 = 180.0;
/// Clears the line under a bar's trigger.
const MENU_OFFSET: f32 = 1.0;

/// A row of a menu, which closes it and runs `on_select`.
pub(crate) fn menu_row(
    label: impl Into<SharedString>,
    on_select: impl Fn() + 'static,
) -> MenuItemElement {
    menu_choice(label, false, on_select)
}

/// A [`menu_row`] that chooses one of a few: the chosen one in the accent on
/// a tint of it.
pub(crate) fn menu_choice(
    label: impl Into<SharedString>,
    chosen: bool,
    on_select: impl Fn() + 'static,
) -> MenuItemElement {
    let label: SharedString = label.into();
    menu_item()
        .on_select(on_select)
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .px(px(ROW_PADDING))
        .when(chosen, |row| row.bg(tokens::chosen_tint))
        .hover(|s| s.bg(move || theme().card))
        .focus_visible(|s| s.bg(move || theme().card))
        .active(|s| s.bg(move || theme().border))
        .child(
            text(label)
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen {
                        theme().primary
                    } else {
                        theme().popover_foreground
                    }
                }),
        )
}

/// A row that opens a menu of its own beside it, of the rows `rows` gives.
pub(crate) fn menu_more(
    label: impl Into<SharedString>,
    rows: impl Fn(MenuRows) -> MenuRows + 'static,
) -> SubmenuElement {
    let opens = menu_row(label, || {}).child(view().flex_1()).child(
        Icon::ChevronRight
            .view(CHEVRON_SIZE)
            .text_color(move || theme().muted_foreground),
    );
    submenu()
        .trigger(opens)
        .child(dynamic(move || untracked(|| rows(MenuRows(Vec::new())).0)))
}

/// What the rows after it are, as a quiet uppercase tag.
pub(crate) fn menu_title(says: &'static str) -> View {
    view()
        .h(px(TITLE_HEIGHT))
        .justify_center()
        .px(px(ROW_PADDING))
        .child(tag(says.to_uppercase()).text_size(px(TITLE_TEXT_SIZE)))
}

/// A line that only says something, in the color of `color`.
pub(crate) fn menu_note(says: &'static str, color: impl Fn() -> AdaptiveColor + 'static) -> View {
    view()
        .h(px(ROW_HEIGHT))
        .justify_center()
        .px(px(ROW_PADDING))
        .child(
            text(says)
                .text_size(px(ROW_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(color),
        )
}

/// The line between groups of a menu's rows.
pub(crate) fn menu_divider() -> MenuSeparatorElement {
    menu_separator()
        .h(px(1.0))
        .my(px(MENU_PADDING))
        .bg(move || theme().border)
}

/// A menu hanging from `trigger`, a cell of a bar, of the `rows` there are
/// as it opens ([`menu_row`]).
pub(crate) fn bar_menu(
    trigger: impl IntoElement,
    rows: impl Fn() -> Vec<AnyElement> + 'static,
) -> View {
    bar_menu_of(signal(false), trigger, rows)
}

/// The same, where more than the press on its cell opens it: it is up while
/// `open` is.
pub(crate) fn bar_menu_of(
    open: Signal<bool>,
    trigger: impl IntoElement,
    rows: impl Fn() -> Vec<AnyElement> + 'static,
) -> View {
    let around = element_ref();
    Back::new(around).follows(move || open.get());
    view()
        .element_ref(&around)
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .child(
            menu()
                .offset(px(MENU_OFFSET))
                .popup_style(panel)
                .open(move || Some(open.get()))
                .on_open_change(move |event: &MenuEvent| {
                    if let MenuEvent::OpenChange(is, _) = event {
                        open.set(*is);
                    }
                })
                .trigger(trigger)
                .child(dynamic(move || untracked(&rows))),
        )
}

/// The rows of a [`subject_menu`] as they are given.
pub(crate) struct MenuRows(Vec<AnyElement>);

impl MenuRows {
    pub(crate) fn child(mut self, row: impl IntoElement) -> Self {
        self.0.push(row.into_element());
        self
    }
}

impl FluentBuilder for MenuRows {}

/// A menu about `subject`, which the secondary button opens where the
/// pointer is, of the rows `rows` gives it ([`menu_row`]). They are made
/// each time it opens and go as it closes: every row of a list has a menu,
/// and hardly any is ever opened.
pub(crate) fn subject_menu(
    subject: impl IntoElement,
    rows: impl Fn(MenuRows) -> MenuRows + 'static,
) -> ContextMenuElement {
    context_menu()
        .popup_style(panel)
        .trigger(subject)
        .child(dynamic(move || untracked(|| rows(MenuRows(Vec::new())).0)))
}

fn panel(style: StyleRefinement) -> StyleRefinement {
    style
        .min_w(px(MENU_WIDTH))
        .py(px(MENU_PADDING))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
}
