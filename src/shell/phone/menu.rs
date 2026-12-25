//! What opens over a page: a block across the bottom of the screen, where the
//! thumb is, with rows to press. It is the menu of a thread, and the list
//! something is chosen from. A press beside it, its own cell and the system's
//! Back close it, and so does any of its rows.

use std::rc::Rc;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::{BAR_TEXT_MOST, CELL_HEIGHT, PADDING, SMALL_SIZE, TEXT_SIZE, under};
use crate::model::aside::{self, Message as AsideMessage, times};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId, news, select};
use crate::shell::Here;
use crate::shell::thread_menu::STAYS;
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, pressable};

/// A row, its line included.
const ROW_HEIGHT: f32 = 48.0;
const PADDING_Y: f32 = 8.0;
const GAP: f32 = 12.0;
const ICON_SIZE: f32 = 14.0;
/// What of the screen it has at the most, and what the page shows through what
/// is over it.
const MOST: f32 = 0.8;
const BACKDROP_OPACITY: f32 = 0.6;

#[derive(Clone)]
struct Open {
    title: SharedString,
    rows: Rc<dyn Fn() -> View>,
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.rows, &other.rows)
    }
}

/// The one of the screen, for every view on it: [`sheet`].
#[derive(Clone, Copy)]
pub(in crate::shell) struct Sheet(Signal<Option<Open>>);

/// The screen's sheet. Call it in a view's body.
pub(in crate::shell) fn sheet() -> Sheet {
    use_context().expect("the phone's screen has one")
}

impl Sheet {
    pub(super) fn new() -> Self {
        Self(signal(None))
    }

    /// Opens it with the rows that `rows` makes, in place of what is in it.
    pub(in crate::shell) fn open(
        self,
        title: impl Into<SharedString>,
        rows: impl Fn() -> View + 'static,
    ) {
        dismiss_keyboard();
        self.0.set(Some(Open {
            title: title.into(),
            rows: Rc::new(rows),
        }));
    }

    pub(in crate::shell) fn close(self) {
        if self.0.with_untracked(Option::is_some) {
            self.0.set(None);
        }
    }

    pub(super) fn view(self) -> impl IntoElement {
        dynamic(move || {
            let open = self.0.get()?;
            Some(untracked(|| self.block(&open).into_element()))
        })
    }

    fn block(self, Open { title, rows }: &Open) -> View {
        on_back_press(move || {
            self.close();
            true
        });
        let border = move || theme().border;
        let head = view()
            .w_full()
            .h(px(CELL_HEIGHT))
            .flex_shrink_0()
            .flex_row()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(border)
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .justify_center()
                    .px(px(PADDING))
                    .child(
                        text(title.clone())
                            .text_size(px(SMALL_SIZE))
                            .max_font_size_multiplier(BAR_TEXT_MOST)
                            .font_weight(FontWeight::SEMIBOLD)
                            .number_of_lines(1)
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                chrome_button(Icon::Close, ICON_SIZE, "Close", Tone::Quiet, move || {
                    self.close();
                })
                .w(px(CELL_HEIGHT))
                .border_l_1()
                .border_color(border),
            );
        view()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .justify_end()
            .child(
                button()
                    .absolute()
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bg(move || theme().background.opacity(BACKDROP_OPACITY))
                    .accessibility_label("Close the menu")
                    .on_press(move || self.close()),
            )
            .child(
                view()
                    .w_full()
                    .max_h(relative(MOST))
                    .bg(move || theme().popover)
                    .border_t_1()
                    .border_color(border)
                    .pb(|| px(under()))
                    .label(title.clone())
                    .child(head)
                    .child(
                        scroll()
                            .flex_shrink(1.0)
                            .min_h(px(0.0))
                            .child(rows().w_full()),
                    ),
            )
    }
}

/// A row, which closes the sheet and then does what it is for.
pub(in crate::shell) fn row(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    choice(label, false, on_press)
}

/// A row that is one of a few; the chosen one is marked.
pub(in crate::shell) fn choice(
    label: impl Into<SharedString>,
    chosen: bool,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    choice_with(label, SharedString::default(), chosen, on_press)
}

/// The same with a line under its name, unless that is empty.
pub(in crate::shell) fn choice_with(
    label: impl Into<SharedString>,
    under: SharedString,
    chosen: bool,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let sheet = sheet();
    let label: SharedString = label.into();
    let row = button()
        .w_full()
        .min_h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .py(px(PADDING_Y))
        .border_b_1()
        .border_color(move || theme().border)
        .when(chosen, |row| row.bg(tokens::chosen_tint));
    pressable!(row, card)
        .selected(chosen)
        .accessibility_label(label.clone())
        .on_press(move || {
            sheet.close();
            on_press();
        })
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(label)
                        .text_size(px(TEXT_SIZE))
                        .number_of_lines(2)
                        .text_color(move || {
                            if chosen {
                                theme().primary
                            } else {
                                theme().popover_foreground
                            }
                        }),
                )
                .when(!under.is_empty(), |says| {
                    says.child(
                        text(under)
                            .text_size(px(SMALL_SIZE))
                            .number_of_lines(1)
                            .text_color(move || theme().muted_foreground),
                    )
                }),
        )
        .when(chosen, |row| {
            row.child(
                Icon::Check
                    .view(ICON_SIZE)
                    .text_color(move || theme().primary),
            )
        })
}

/// A row that has the sheet show others, under its own name.
pub(in crate::shell) fn more(
    label: &'static str,
    rows: impl Fn() -> View + Clone + 'static,
) -> ButtonElement {
    let sheet = sheet();
    row(label, move || sheet.open(label, rows.clone())).child(
        Icon::ChevronRight
            .view(ICON_SIZE)
            .text_color(tokens::text_faint),
    )
}

/// The menu of a thread: how it is put out of the way and brought back
/// ([`crate::model::aside`]), as it is while the sheet opens.
pub(in crate::shell) fn of_thread(here: Here, sheet: Sheet, id: ThreadId) {
    let title = here.store.peek(|model| select::line(model, id).title);
    sheet.open(title, move || thread_rows(here, id));
}

/// The rows of that.
pub(super) fn thread_rows(here: Here, id: ThreadId) -> View {
    let store = here.store;
    let threads = move |message| here.dispatch(Message::Threads(message));
    let put = move |message| here.dispatch(Message::Aside(message));
    let back = move || put(AsideMessage::BroughtBack(id));
    let (shelf, seen, muted) = store.peek(|model| {
        let shelf = aside::shelf_of(model, id);
        (shelf, aside::seen(model, id), news::is_muted(model, id))
    });
    if shelf == Some(aside::Shelf::Archived) {
        return view().child(row("Restore", back));
    }
    let stays = store.select(move |model| aside::stays(model, id, seen));
    let snooze =
        move || {
            let times = times::ready(Store::epoch()).into_iter();
            view().children(times.map(|(name, until)| {
                row(name, move || put(AsideMessage::Snoozed(id, until, seen)))
            }))
        };
    view()
        .child(when(stays, || super::rows::warning(STAYS)))
        .when(shelf.is_some(), |rows| rows.child(row("Bring back", back)))
        .when(shelf != Some(aside::Shelf::Settled), |rows| {
            rows.child(row("Settle", move || put(AsideMessage::Settled(id, seen))))
        })
        .child(more("Snooze", snooze))
        .child(row("Archive", move || threads(ThreadMessage::Archived(id))))
        .child(row(if muted { "Unmute" } else { "Mute" }, move || {
            threads(ThreadMessage::Muted(id, !muted));
        }))
}
