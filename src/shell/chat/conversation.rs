//! The entries of a thread in a virtual list. It follows its end until the
//! user scrolls up, and begins again where the thread was left.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_base::{button, theme};
use nsh_core::WheelEvent;
use nsh_core::prelude::*;

use super::entries::{self, Shape};
use super::row::ROW_HEIGHT;
use crate::model::chat::{self, Message as ChatMessage, Scroll as Place};
use crate::model::settings::WhileWorking;
use crate::model::{EntryId, Message, Status, ThreadId};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, pressable};

/// The height of an entry nobody measured yet: a row's, as most are. A new
/// row at the end then is where it stays; were it guessed taller, the list
/// would go past it and come back.
const ESTIMATED_HEIGHT: f32 = ROW_HEIGHT + CHROME_BORDER_WIDTH;
/// How near its end the list follows it.
const END_ROOM: f32 = 24.0;
/// The room under the last entry.
const END_PADDING: f32 = 16.0;
const JUMP_HEIGHT: f32 = 28.0;
const JUMP_TEXT_SIZE: f32 = 11.0;
const JUMP_ICON_SIZE: f32 = 12.0;
const JUMP_GAP: f32 = 6.0;
/// How long after a turn of the wheel the list is where the user put it.
const WHEELED: Duration = Duration::from_millis(400);
/// How long a list that is to be at its end may be on its way there.
const SETTLED: Duration = Duration::from_millis(250);
/// From farther than this many views off, a jump to the end does not glide.
const GLIDE_VIEWS: f32 = 3.0;

/// What the list last told of itself.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Seen {
    offset: f32,
    content: f32,
    width: f32,
    height: f32,
    /// How far under the view its end is.
    left: f32,
}

impl Seen {
    fn of(event: &ScrollEvent) -> Self {
        let (offset, content) = (event.offset.y.0, event.content_size.height.0);
        let (width, height) = (event.size.width.0, event.size.height.0);
        Self {
            offset,
            content,
            width,
            height,
            left: content - height - offset,
        }
    }

    /// Whether the user took it here from `before` (by its scroll bar or a
    /// key): it went up by more than its content shrank, and nothing was
    /// laid out anew.
    fn moved_up_from(self, before: Self) -> bool {
        let shrank = (before.content - self.content).max(0.0);
        self.width == before.width && self.offset < before.offset - shrank - 1.0
    }
}

/// The conversation of a thread that has one.
pub(super) fn conversation(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let count = store.select(move |model| {
        model
            .threads
            .get(&thread)
            .map_or(0, |thread| thread.conversation.len())
    });
    let follows = store.select(move |model| chat::follows_end(model, thread));
    let rows = element_ref();
    let owner = Owner::current();
    let scrolled = move |place| {
        store.dispatch(Message::Chat(ChatMessage::Scrolled(thread, place)));
    };

    let left_at = store.peek(|model| model.threads.get(&thread).map(|of| of.view.scroll));
    // The list reports where it is while it is brought to where it was
    // left, and while it glides to its end; those are not the user's.
    let brought = Rc::new(Cell::new(false));
    let seen = Rc::new(Cell::new(Seen::default()));
    let list = list(count, move |at| {
        // A cell goes from one entry to another as the list scrolls: what
        // it shows is made for the entry it is at.
        dynamic(move || {
            let entry = EntryId(at.index() as u32);
            untracked(|| entries::entry(thread, entry).into_element())
        })
    })
    .estimated_item_size(px(ESTIMATED_HEIGHT))
    .follow_end(px(END_ROOM))
    .follow_end_animated(true)
    .content_padding_bottom(px(END_PADDING))
    .footer(footer(thread));
    let list = match left_at {
        Some(Place::At { entry, offset }) => {
            brought.set(true);
            let brought = brought.clone();
            request_animation_frame(move |_| {
                rows.scroll_to_index(entry.0, Percentage(0.0), px(-offset), false);
                request_animation_frame(move |_| brought.set(false));
            });
            list.initial_scroll_index(entry.0 as usize)
        }
        _ => list.initial_scroll_at_end(),
    };

    // Something else than a scroll brought it to its end: a message sent,
    // or the cell under it.
    let jump = {
        let (brought, seen) = (brought.clone(), seen.clone());
        move || {
            let seen = seen.get();
            if seen.left <= END_ROOM {
                return;
            }
            let glides = seen.left <= GLIDE_VIEWS * seen.height;
            brought.set(glides);
            rows.scroll_to_end(glides);
        }
    };
    effect(move || {
        if follows.get() {
            jump();
        }
    });

    // Its entries are measured as they come into view, and it is measured
    // itself: that too can take it from its end. It goes back once that
    // settles.
    let checks = Rc::new(Cell::new(0u32));
    let settle = {
        let seen = seen.clone();
        move || {
            let check = checks.get() + 1;
            checks.set(check);
            let (checks, seen) = (checks.clone(), seen.clone());
            set_timeout(SETTLED, move || {
                if checks.get() == check && follows.get_untracked() && seen.get().left > END_ROOM {
                    rows.scroll_to_end(false);
                }
            });
        }
    };
    let wheeled = Rc::new(Cell::new(None::<Instant>));
    let wheel = {
        let (wheeled, brought) = (wheeled.clone(), brought.clone());
        move |_: &WheelEvent| {
            wheeled.set(Some(nsh_core::time::now()));
            brought.set(false);
        }
    };

    let list = list
        .element_ref(&rows)
        .on_scroll(move |event: &ScrollEvent| {
            let now = Seen::of(event);
            let before = seen.replace(now);
            if now.left <= END_ROOM {
                brought.set(false);
                scrolled(Place::End);
                return;
            }
            if brought.get() {
                return;
            }
            let by_wheel = wheeled
                .get()
                .is_some_and(|at| nsh_core::time::now().saturating_duration_since(at) < WHEELED);
            if follows.get_untracked() && !by_wheel && !now.moved_up_from(before) {
                owner.run(&settle);
                return;
            }
            owner.run(|| {
                spawn(async move {
                    if let Some(position) = rows.measure_scroll_position().await {
                        scrolled(Place::At {
                            entry: EntryId(position.index),
                            offset: position.offset.0,
                        });
                    }
                });
            });
        })
        .flex_1()
        .min_h(px(0.0));

    view()
        .flex_1()
        .min_h(px(0.0))
        .on_wheel(wheel)
        .child(list)
        .child(when(
            move || !follows.get(),
            move || to_the_end(thread, move || scrolled(Place::End)),
        ))
}

/// Under the last entry while the agent works, where the composer does not
/// tell that it does.
fn footer(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    // Whether it works, and whether what is over it owns no line.
    let working = store.select(move |model| {
        let thread = model.threads.get(&thread)?;
        let (_, last) = thread.conversation.last()?;
        let told = model.settings.composer == WhileWorking::Compact && thread.parent.is_none();
        (thread.status == Status::Running && !told).then(|| Shape::of(last) == Shape::Prose)
    });
    dynamic(move || {
        working.get().map(|follows_prose| {
            untracked(|| {
                view()
                    .w_full()
                    .when(follows_prose, |row| {
                        row.border_t_1().border_color(move || theme().border)
                    })
                    .child(entries::working(thread))
            })
        })
    })
}

/// The cell under a conversation that was scrolled up: the way back, or to
/// what waits there.
fn to_the_end(thread: ThreadId, jump: impl Fn() + 'static) -> View {
    let Here { store, .. } = here();
    let waits = store.select(move |model| {
        model
            .threads
            .get(&thread)
            .is_some_and(|thread| thread.status.awaits_user())
    });
    let says = move || {
        if waits.get() {
            SharedString::from("Waiting for your answer")
        } else {
            "Jump to latest".into()
        }
    };
    let color = move || {
        if waits.get() {
            tokens::warning()
        } else {
            theme().primary
        }
    };
    let cell = button()
        .w_full()
        .h(px(JUMP_HEIGHT))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(JUMP_GAP))
        .style_when(waits, |s| s.bg(tokens::warning_tint));
    view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            pressable!(cell, background)
                .accessibility_label(says)
                .on_press(jump)
                .child(Icon::ChevronDown.view(JUMP_ICON_SIZE).text_color(color))
                .child(
                    text(says)
                        .text_size(px(JUMP_TEXT_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::Seen;

    #[test]
    fn only_a_way_up_that_no_layout_explains_is_the_users() {
        let at = |offset, content, width| Seen {
            offset,
            content,
            width,
            ..Seen::default()
        };
        let before = at(500.0, 1_000.0, 600.0);
        assert!(at(440.0, 1_000.0, 600.0).moved_up_from(before));
        // While text streams in under it, too.
        assert!(at(440.0, 1_020.0, 600.0).moved_up_from(before));
        // Its content grew, shrank, or was laid out in another width.
        assert!(!at(500.0, 1_200.0, 600.0).moved_up_from(before));
        assert!(!at(460.0, 960.0, 600.0).moved_up_from(before));
        assert!(!at(300.0, 1_000.0, 900.0).moved_up_from(before));
    }
}
