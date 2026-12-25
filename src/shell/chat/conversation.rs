//! The rows of a thread in a virtual list ([`turns`] tells which). It follows
//! its end until the user scrolls up, and begins again where the thread was
//! left.
//!
//! A finger moves it too: from when it began to drag until the list came to rest
//! ([`Hand`]), it is where the user put it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_base::theme;
use nsh_core::WheelEvent;
use nsh_core::element::KeyboardTaps;
use nsh_core::prelude::*;

use super::entries::{self, Shape};
use super::find;
use super::row;
use super::turn;
use crate::model::chat::{self, Message as ChatMessage, Scroll as Place};
use crate::model::computer::{self, Earlier, Message as ComputerMessage};
use crate::model::conversation::EntryKind;
use crate::model::settings::WhileWorking;
use crate::model::turns::{self, Row, Work};
use crate::model::{Message, Model, Status, ThreadId};
use crate::shell::{Here, here, phone};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, button, pressable, strip};

/// The height of an entry nobody measured yet: a row's, as most are. A new
/// row at the end then is where it stays; were it guessed taller, the list
/// would go past it and come back.
fn estimated_height() -> f32 {
    row::height() + CHROME_BORDER_WIDTH
}

/// How near its end the list follows it.
const END_ROOM: f32 = 24.0;
/// The room under the last entry.
const END_PADDING: f32 = 16.0;
fn jump_height() -> f32 {
    phone::size(28.0, phone::CELL_HEIGHT)
}

const JUMP_ICON_SIZE: f32 = 12.0;
const JUMP_GAP: f32 = 6.0;
/// How long after a turn of the wheel, or after a turn was unfolded, the
/// list is where the user put it.
const PUT: Duration = Duration::from_millis(400);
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

/// A finger that moves the list, and what it set going.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Hand {
    #[default]
    Off,
    Drags,
    /// It let go, and the list glides on.
    Threw,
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

/// What a row is made of once, and not again as that changes.
#[derive(PartialEq)]
enum Told {
    Entry(Shape),
    End(EntryKind),
    Work(Option<Work>),
}

impl Told {
    fn of(model: &Model, thread: ThreadId, row: Row) -> Option<Self> {
        let entry = match row {
            Row::Work(first) => return Some(Self::Work(turns::work(model, thread, first))),
            Row::Entry(id) => model.threads.get(&thread)?.conversation.get(id)?,
        };
        Some(match Shape::of(entry) {
            Shape::End => Self::End(entry.kind.clone()),
            shape => Self::Entry(shape),
        })
    }
}

/// The conversation of a thread that has one.
pub(super) fn conversation(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let rows = store.select(move |model| turns::rows(model, thread));
    let follows = store.select(move |model| chat::follows_end(model, thread));
    let reach = element_ref();
    let owner = Owner::current();
    let scrolled = move |place| {
        store.dispatch(Message::Chat(ChatMessage::Scrolled(thread, place)));
    };

    let place = move || store.peek(|model| model.threads.get(&thread).map(|of| of.view.scroll));
    // The way to words that were found begins at their row: from there on it
    // is that one's ([`find::follow`]), and nothing else is to move the list.
    let goes_to = find::begins_at(thread);
    let left_at = match goes_to {
        Some(row) => Some(Place::At { row, offset: 0.0 }),
        None => place(),
    };
    // The list reports where it is while it is brought to where it was
    // left, and while it glides to its end; those are not the user's.
    let brought = Rc::new(Cell::new(false));
    let seen = Rc::new(Cell::new(Seen::default()));
    let put = Rc::new(Cell::new(None::<Instant>));
    let hand = Rc::new(Cell::new(Hand::default()));
    let bring_to = move |row, offset: f32| {
        let at = rows.with_untracked(|rows| turns::index_of(rows, row));
        reach.scroll_to_index(at as u32, Percentage(0.0), px(-offset), false);
    };
    // A list at its end would follow it, away from the row that was pressed:
    // that row stays where it is, and what it unfolds comes under it.
    let flip = {
        let put = put.clone();
        move |message| {
            let put = put.clone();
            spawn(async move {
                let top = reach.measure_scroll_position().await;
                let row =
                    |index: u32| rows.with_untracked(|rows| rows.get(index as usize).copied());
                let row = top.and_then(|top| Some((row(top.index)?, top.offset)));
                put.set(Some(nsh_core::time::now()));
                store.dispatch(Message::Chat(message));
                if let Some((row, offset)) = row {
                    bring_to(row, offset.0);
                }
            });
        }
    };
    let list = list(
        move || rows.with(Vec::len),
        move |at| {
            // A cell goes from one row to another as the list scrolls: what
            // it shows is made for the row it is at.
            let row_at = move |at: usize| rows.with(|rows| rows.get(at).copied());
            let row = computed(move || row_at(at.index()));
            // What is at a place stays what it is, but where the computer tells
            // a phone all of it anew.
            let is = phone::is_drawn()
                .then(|| store.select(move |model| Told::of(model, thread, row_at(at.index())?)));
            let after_prose = computed(move || {
                let over = at.index().checked_sub(1).and_then(row_at);
                let Some(Row::Entry(over)) = over else {
                    return false;
                };
                let shape = store.peek(|model| Shape::at(model, thread, over));
                shape == Some(Shape::Prose)
            });
            let flip = flip.clone();
            dynamic(move || {
                let row = row.get();
                if let Some(is) = is {
                    is.with(|_| {});
                }
                let flip = flip.clone();
                untracked(|| match row {
                    Some(Row::Entry(entry)) => {
                        let flip = move || flip(ChatMessage::Flipped(thread, entry));
                        entries::entry(thread, entry, after_prose, flip).into_element()
                    }
                    Some(Row::Work(first)) => {
                        let flip = move || flip(ChatMessage::TurnFlipped(thread, first));
                        turn::work(thread, first, flip).into_element()
                    }
                    None => view().into_element(),
                })
            })
        },
    )
    .key_at(move |at| rows.with(|rows| rows[at]))
    .estimated_item_size(px(estimated_height()))
    .follow_end(px(END_ROOM))
    .follow_end_animated(true)
    .content_padding_bottom(px(END_PADDING))
    .footer(footer(thread))
    // Of a long thread a phone has only the end at first.
    .when(phone::is_drawn(), |list| {
        list.header(earlier(thread)).on_load_more_at_start(move || {
            if store.peek(|model| computer::earlier(model, thread)) == Earlier::There {
                store.dispatch(Message::Computer(ComputerMessage::EarlierWanted(thread)));
            }
        })
    });
    let list = match left_at {
        Some(Place::At { row, offset }) => {
            let at = rows.with_untracked(|rows| turns::index_of(rows, row));
            if goes_to.is_some() {
                put.set(Some(nsh_core::time::now()));
            } else {
                brought.set(true);
                let brought = brought.clone();
                request_animation_frame(move |_| {
                    bring_to(row, offset);
                    request_animation_frame(move |_| brought.set(false));
                });
            }
            list.initial_scroll_index(at)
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
            reach.scroll_to_end(glides);
        }
    };
    effect(move || {
        if follows.get() {
            jump();
        }
    });

    find::follow(
        thread,
        find::List {
            reach,
            bring_to,
            row_at: move |at: u32| rows.with_untracked(|rows| rows.get(at as usize).copied()),
            put: put.clone(),
            arrived: {
                let seen = seen.clone();
                move |row, offset| {
                    if seen.get().left > END_ROOM {
                        scrolled(Place::At { row, offset });
                    }
                }
            },
        },
    );

    // A turn that ends folds, and may leave less than the view has room for:
    // the list is told where to be, as it would stay past an edge of that.
    let ended = store.select(move |model| {
        let thread = model.threads.get(&thread);
        thread.map_or(0, |thread| thread.conversation.turns().len())
    });
    let known = Cell::new(ended.get_untracked());
    effect(move || {
        let ended = ended.get();
        if known.replace(ended) != ended {
            match place() {
                Some(Place::At { row, offset }) => bring_to(row, offset),
                _ => reach.scroll_to_end(false),
            }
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
                    reach.scroll_to_end(false);
                }
            });
        }
    };
    let wheel = {
        let (put, brought) = (put.clone(), brought.clone());
        move |_: &WheelEvent| {
            put.set(Some(nsh_core::time::now()));
            brought.set(false);
        }
    };

    // A glide that follows tells of itself after this.
    let let_go = {
        let (hand, put) = (hand.clone(), put.clone());
        move || {
            hand.set(Hand::Off);
            put.set(Some(nsh_core::time::now()));
        }
    };
    // It tells where it is scrolled to, and not that it or what is in it got another
    // size, by which its end can come into sight too: as the keyboard goes.
    let sizes = Rc::new(Cell::new((0.0f32, 0.0f32)));
    let resized = {
        let (seen, hand) = (seen.clone(), hand.clone());
        move |content: Option<f32>, height: Option<f32>| {
            let was = sizes.get();
            let (content, height) = (content.unwrap_or(was.0), height.unwrap_or(was.1));
            sizes.set((content, height));
            let known = content > 0.0 && height > 0.0;
            let left = content - height - seen.get().offset;
            if known && left <= END_ROOM && !follows.get_untracked() && hand.get() == Hand::Off {
                scrolled(Place::End);
            }
        }
    };
    let grew = resized.clone();
    let (drags, throws, rests) = (hand.clone(), hand.clone(), let_go.clone());
    let stops_gliding = brought.clone();

    let list = list
        .element_ref(&reach)
        // A tap on what is pressed presses it at once; any other takes the
        // keyboard away.
        .keyboard_taps(KeyboardTaps::Handled)
        .on_scroll_drag_start(move |_: &Point<Points>| {
            drags.set(Hand::Drags);
            stops_gliding.set(false);
        })
        .on_scroll_drag_end(move |_: &Point<Points>| let_go())
        .on_momentum_start(move |_: &Point<Points>| throws.set(Hand::Threw))
        .on_momentum_end(move |_: &Point<Points>| rests())
        .on_content_size_change(move |size: &Size<Points>| grew(Some(size.height.0), None))
        .on_layout(move |frame: &Bounds<Points>| resized(None, Some(frame.size.height.0)))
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
            let by_user = hand.get() != Hand::Off
                || put
                    .get()
                    .is_some_and(|at| nsh_core::time::now().saturating_duration_since(at) < PUT);
            // On a phone nothing but a finger does, and Android tells of each place the
            // list passes as the keyboard comes and goes or the phone is turned.
            let by_user = by_user || !phone::is_drawn() && now.moved_up_from(before);
            if follows.get_untracked() && !by_user {
                owner.run(&settle);
                return;
            }
            owner.run(|| {
                spawn(async move {
                    let Some(position) = reach.measure_scroll_position().await else {
                        return;
                    };
                    let row =
                        rows.with_untracked(|rows| rows.get(position.index as usize).copied());
                    if let Some(row) = row {
                        let offset = position.offset.0;
                        scrolled(Place::At { row, offset });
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

/// Over the first entry a phone has, where there is more before it: the way to
/// that, for a list too short to be scrolled there.
fn earlier(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let earlier = store.select(move |model| computer::earlier(model, thread));
    let bring = move || store.dispatch(Message::Computer(ComputerMessage::EarlierWanted(thread)));
    let border = move || theme().border;
    dynamic(move || match earlier.get() {
        Earlier::None => None,
        Earlier::There => Some(
            button("Show what was said before", bring)
                .w_full()
                .h(px(phone::CELL_HEIGHT))
                .justify_center()
                .border_b_1()
                .border_color(border)
                .into_element(),
        ),
        Earlier::Asked => Some(
            strip("Loading what was said before\u{2026}")
                .border_b_1()
                .border_color(border)
                .into_element(),
        ),
    })
}

/// Under the last entry while the agent works, where the composer does not
/// tell that it does.
fn footer(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    // Whether it works, and whether what is over it owns no line.
    let working = store.select(move |model| {
        let thread = model.threads.get(&thread)?;
        let (_, last) = thread.conversation.last()?;
        let told = model.settings.composer == WhileWorking::Compact
            && thread.parent.is_none()
            && !phone::is_drawn();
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
/// what waits there. On a phone that is in sight, over the message box.
fn to_the_end(thread: ThreadId, jump: impl Fn() + 'static) -> View {
    let Here { store, .. } = here();
    let waits = store.select(move |model| {
        model
            .threads
            .get(&thread)
            .is_some_and(|thread| thread.status.awaits_user() && !phone::is_drawn())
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
    let cell = nsh_base::button()
        .w_full()
        .h(px(jump_height()))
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
                        .text_size(px(row::text_size()))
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
