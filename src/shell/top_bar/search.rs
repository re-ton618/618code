//! The thread search in the window's bar, and what it finds under it. It
//! gives way where the window is narrow ([`Place`]).

use nsh_base::{ButtonElement, button, input, theme};
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use super::{MORE_ICON_SIZE, MORE_WIDTH};
use crate::model::chrome::{self, Message as ChromeMessage};
use crate::model::select::{self, ThreadLine};
use crate::model::tabs::Kind;
use crate::model::{Message, Status, ThreadId};
use crate::shell::Here;
use crate::shell::parts::{BAR_ICON_SIZE, quiet_color, status_mark};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, selection, strip};

/// The cell, its edges included, where there is room for it.
const WIDTH: f32 = 300.0;
/// Its inset, and the room between its icon and its field.
const PADDING: f32 = 10.0;
const ICON_GAP: f32 = 6.0;
const TEXT_SIZE: f32 = 11.0;
/// What hangs under the search: no narrower than this, though the cell is.
const RESULTS_LEAST_WIDTH: f32 = 300.0;
const RESULTS_MAX_HEIGHT: f32 = 402.0;
const RESULT_HEIGHT: f32 = 40.0;
const RESULT_PADDING: f32 = 10.0;
const RESULT_TITLE_SIZE: f32 = 11.0;
const RESULT_LINE_SIZE: f32 = 10.0;
/// Clears the bar's line.
const RESULTS_OFFSET: f32 = 1.0;

/// Where the search is in the room between the bar's cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    /// Before it, from the leading cells on.
    before: f32,
    width: f32,
    /// It meets the trailing cells, whose edge is there already.
    meets_last: bool,
}

impl Place {
    /// In the middle of a bar `bar` wide, or as near to it as its `leading`
    /// and `trailing` cells leave it room.
    pub(super) fn of(bar: f32, leading: f32, trailing: f32) -> Self {
        let room = (bar - leading - trailing).max(0.0);
        let width = WIDTH.min(room);
        let centered = ((bar - width) / 2.0).round() - leading;
        let before = centered.clamp(0.0, room - width);
        Self {
            before,
            width,
            meets_last: before + width >= room,
        }
    }
}

/// The search: what is typed in it narrows the sidebar, and the threads
/// found hang under it, the arrows going through them.
pub(super) fn search(here: Here, place: Memo<Place>) -> impl IntoElement {
    let Here { store, window } = here;
    let border = move || theme().border;
    let query = store.select(move |model| chrome::search(model, window).to_owned());
    let found = store.select(move |model| chrome::found(model, window));
    let searches = store.select(move |model| chrome::searches(model, window));
    // The one the arrows are on. Another search begins at the first.
    let picked = signal(0usize);
    // Closed without a choice; what is typed still narrows the sidebar.
    let dismissed = signal(false);
    let cell = element_ref();

    let change = move |text: String| {
        batch(|| {
            picked.set(0);
            dismissed.set(false);
            here.dispatch(Message::Chrome(ChromeMessage::SearchChanged(window, text)));
        });
    };
    let open = move |thread: ThreadId| {
        here.show(Kind::Thread(thread));
        change(String::new());
        store.leave_search(window);
    };
    let give_up = move || {
        change(String::new());
        store.leave_search(window);
    };
    let step = move |by: isize| {
        let count = found.with_untracked(Vec::len);
        if count > 0 {
            dismissed.set(false);
            picked.update(|at| *at = at.saturating_add_signed(by).min(count - 1));
        }
    };

    // Bound, not heard by the field: a line of text has no use for the
    // arrows, and the platform would move the focus on.
    let focused = signal(false);
    effect(move || {
        if !(focused.get() && searches.get()) {
            return;
        }
        for (key, by) in [("down", 1), ("up", -1)] {
            let options = KeyOptions {
                when: When::Always,
                repeat: true,
                for_focus: true,
                ..KeyOptions::default()
            };
            on_key_with(key, options, move |_| step(by));
        }
    });

    let field = input()
        .element_ref(&store.search(window))
        .label("Search threads")
        .value(query)
        .on_change(move |text: &str| change(text.to_owned()))
        .on_key_press(move |key: &str| {
            if key == "Escape" {
                give_up();
            }
        })
        .on_focus(move || {
            focused.set(true);
            dismissed.set(false);
        })
        .on_blur(move || focused.set(false))
        .on_submit(move |_: &str| {
            let at = picked.get_untracked();
            match found.with_untracked(|found| found.get(at).copied()) {
                Some(thread) => open(thread),
                // Nothing is called that: what is typed is to be changed.
                None if searches.get_untracked() => {}
                None => store.leave_search(window),
            }
        })
        .placeholder("Search threads")
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().popover))
        .flex_1()
        .min_w(px(0.0))
        .text_size(px(TEXT_SIZE))
        .text_color(move || theme().foreground);
    let clear = when(searches, move || {
        chrome_button(
            Icon::Close,
            MORE_ICON_SIZE,
            "Clear the search",
            Tone::Quiet,
            move || {
                change(String::new());
                store.search(window).focus();
            },
        )
        .w(px(MORE_WIDTH))
        // To the cell's edge, over its inset.
        .mr(px(-PADDING))
    });
    let shown = computed(move || searches.get() && !dismissed.get());

    view()
        .element_ref(&cell)
        .ml(move || px(place.get().before))
        .w(move || px(place.get().width))
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(ICON_GAP))
        .px(px(PADDING))
        // At its place's start the cell before it has the line.
        .border_l(move || {
            AbsoluteLength::from(px(if place.get().before > 0.0 { 1.0 } else { 0.0 }))
        })
        .border_r(move || AbsoluteLength::from(px(if place.get().meets_last { 0.0 } else { 1.0 })))
        .border_color(border)
        .focus_within(|s| s.bg(move || theme().popover))
        .window_drag(false)
        .child(
            Icon::Search
                .view(BAR_ICON_SIZE)
                .text_color(tokens::text_faint),
        )
        .child(field)
        .child(clear)
        .child(when(shown, move || {
            overlay()
                .anchor(&cell)
                .placement(Placement::Bottom)
                .align(Align::Start)
                .offset(px(RESULTS_OFFSET))
                .on_press_outside(move |_: &Point<Points>| dismissed.set(true))
                .on_cancel(give_up)
                .w(move || px(place.get().width.max(RESULTS_LEAST_WIDTH)))
                .bg(move || theme().popover)
                .border_1()
                .border_color(border)
                .child(results(here, found, picked, open))
        }))
}

/// The threads found, the picked one in the accent.
fn results(
    here: Here,
    found: Memo<Vec<ThreadId>>,
    picked: Signal<usize>,
    open: impl Fn(ThreadId) + Copy + 'static,
) -> View {
    let none = computed(move || found.with(Vec::is_empty));
    let list = element_ref();
    // The picked one stays in sight.
    effect(move || {
        let bottom = (picked.get() + 1) as f32 * RESULT_HEIGHT;
        let past = (bottom - RESULTS_MAX_HEIGHT).max(0.0);
        list.scroll_to(point(px(0.0), px(past)), false);
    });
    view()
        .w_full()
        .role(AccessibilityRole::List)
        .label("Threads found")
        .child(when(none, || strip("No threads found.")))
        .child(
            scroll()
                .element_ref(&list)
                .w_full()
                .max_h(px(RESULTS_MAX_HEIGHT))
                .child(each(
                    found,
                    |thread| *thread,
                    move |thread, at| {
                        let id = thread.get_untracked();
                        let is_picked = computed(move || at.get() == picked.get());
                        result(here, id, is_picked)
                            .on_mouse_enter(move |_: &MouseEvent| {
                                picked.set(at.get_untracked());
                            })
                            .on_press(move || open(id))
                    },
                )),
        )
}

/// A thread found: its title over its project, and its status at the end.
fn result(Here { store, .. }: Here, id: ThreadId, picked: Memo<bool>) -> ButtonElement {
    let line = store.select(move |model| select::line(model, id));
    let of = move |read: fn(&ThreadLine) -> SharedString| move || line.with(read);
    let status = move || -> Status { line.with(|line| line.status) };
    button()
        .w_full()
        .h(px(RESULT_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(RESULT_PADDING))
        .px(px(RESULT_PADDING))
        .style_when(picked, |s| s.bg(tokens::chosen_tint))
        .active(|s| s.bg(move || theme().border))
        .selected(picked)
        .accessibility_label(of(|line| line.title.clone()))
        .child(status_mark(status))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(of(|line| line.title.clone()))
                        .text_size(px(RESULT_TITLE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || {
                            if picked.get() {
                                theme().primary
                            } else {
                                theme().popover_foreground
                            }
                        }),
                )
                .child(
                    text(of(|line| line.project.clone()))
                        .text_size(px(RESULT_LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(of(|line| line.status.label().into()))
                .flex_shrink_0()
                .text_size(px(RESULT_LINE_SIZE))
                .number_of_lines(1)
                .text_color(move || quiet_color(status())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_leaves_the_middle_and_then_gets_smaller_where_there_is_no_room() {
        let place = |before, width, meets_last| Place {
            before,
            width,
            meets_last,
        };
        assert_eq!(Place::of(1422.0, 240.0, 80.0), place(321.0, 300.0, false));
        // The middle would be over the cells before it.
        assert_eq!(Place::of(700.0, 240.0, 80.0), place(0.0, 300.0, false));
        assert_eq!(Place::of(542.0, 240.0, 80.0), place(0.0, 222.0, true));
        assert_eq!(Place::of(200.0, 240.0, 80.0), place(0.0, 0.0, true));
    }
}
