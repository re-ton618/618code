//! The composer along the bottom of a thread's tab: one bar, the field
//! between what the message is written with at the left and what it can take
//! along and the cell that sends it at the right.
//!
//! While the thread works it is one line ([`compact()`]), if Settings has it
//! so, and the bar folds to that line: a light runs along it while the agent
//! works, and nothing else. Pointed at, typed in or given the keyboard, the
//! composer opens over the end of the conversation: the line keeps its room,
//! so what is above never moves. The composer closes again once it is let go.
//! Only while an approval waits does it push the conversation up instead, as
//! that ends with the cells that answer it.
//!
//! The field is there in either form, and keeps the keyboard and its caret:
//! typing alone opens it. A message sent leaves it open while it keeps the
//! keyboard. While one speaks a message it is open too: a microphone never
//! listens unseen ([`voice`]).
//!
//! What is typed while the thread works can go into the turn that runs, or wait
//! for its end ([`crate::model::steering`]). The cell that sends does what a
//! mere Enter does; one before it sends the other way.
//!
//! A phone has a box of its own around the same field and strips
//! (`shell/phone/composer.rs`).

pub(in crate::shell) mod field;
pub(in crate::shell) mod hints;
mod limit;
mod pastes;
mod strips;
mod voice;

use std::time::Duration;

use nsh_base::theme;
use nsh_core::prelude::*;

use self::field::{PADDING_Y, field, line_height};
use self::hints::hints;
use self::limit::limit;
use self::strips::{attached, queue};
use super::compact::{self, compact};
use super::menus;
use crate::agent::Permission;
use crate::model::aim;
use crate::model::hints as offered;
use crate::model::keybinds::Action;
use crate::model::select;
use crate::model::settings::{Sending, WhileWorking};
use crate::model::spending;
use crate::model::steering;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, Status, ThreadId, commands, subagents, voice as speech};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, keys};
use crate::shell::{Here, here, phone};
use crate::store::Composer;
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{Icon, Tone, chrome_button, hint, strip, warning_strip};

/// The cells under the field.
const CELLS_HEIGHT: f32 = 38.0;
/// How long the pointer is over the compact line before that opens, so that
/// one on its way to the bottom bar passes; and how long it may be off the
/// open composer before that closes.
const OPENS_AFTER: Duration = Duration::from_millis(90);
const CLOSES_AFTER: Duration = Duration::from_millis(250);
/// How the composer comes in over the line, and goes: in milliseconds, and
/// from how far under its place.
const OPENS_MS: f32 = 140.0;
const RISE: f32 = 10.0;
/// A tab narrower than this has an icon for its model.
const NARROW: f32 = 460.0;

/// Whether the composer gives its room to the conversation. A thread that
/// waits for an answer in words has the whole of it, whatever else it `asks`.
fn makes_room(status: Status, asks: bool, composer: WhileWorking) -> bool {
    composer == WhileWorking::Compact
        && matches!(status, Status::Running | Status::AwaitsApproval)
        && !asks
}

/// The composer, and before it the room its line takes of the tab while it
/// opens over the conversation. Both are the tab's own children.
pub(in crate::shell) fn composer(thread: ThreadId) -> [AnyElement; 2] {
    let Here { store, .. } = here();
    let Composer {
        written,
        setup,
        commanded,
        permissions,
        ..
    } = store.composer(thread);
    // A tab that comes back does so without its panel or menu.
    cleanup(move || {
        commanded.replace(false);
        setup.close();
        permissions.set(false);
    });
    effect(move || {
        if !setup.is_open() {
            commanded.replace(false);
        }
    });
    let status = store.select(move |model| select::status(model, thread));
    let setting = store.select(|model| model.settings.composer);
    let hinted = store.select(move |model| offered::takes_room(model, thread));
    let answers = store.select(move |model| {
        let of = model.threads.get(&thread);
        of.is_some_and(|of| of.asks().is_some())
    });
    let compacts =
        computed(move || makes_room(status.get(), answers.get(), setting.get()) && !hinted.get());
    let pointed = signal(false);
    let speaks = store.select(move |model| speech::strip(model, thread).is_some());
    let costs = store.select(move |model| spending::told(model, thread).is_some());
    // Where what is typed goes: the placeholder is gone by then.
    let goes = store.select(move |model| aim::line(model, thread));
    let outlived = store.select(move |model| subagents::outlived(model, thread));
    let small = computed(move || {
        let tells = speaks.get()
            || costs.get()
            || goes.with(Option::is_some)
            || outlived.with(Option::is_some);
        let hangs = setup.is_open() || permissions.get();
        let used = pointed.get() || written.get() || hangs || tells;
        compacts.get() && !used
    });
    let asks = move || status.get() == Status::AwaitsApproval;
    let over = computed(move || compacts.get() && (small.get() || !asks()));

    // Only the last time the pointer came or went counts.
    let turns = stored(0u32);
    let owner = Owner::current();
    let point = move |on: bool| {
        let turn = turns.with(|turns| {
            *turns += 1;
            *turns
        });
        let after = if on { OPENS_AFTER } else { CLOSES_AFTER };
        owner.run(|| {
            set_timeout(after, move || {
                if turns.get() == turn {
                    pointed.set(on);
                }
            });
        });
    };

    let width = signal(NARROW);
    let spoken = computed(move || width.get() >= NARROW);
    // How tall the field's text is: the bar grows with it.
    let typed = signal(line_height());
    let begins = signal(0.0);
    let whole = view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .opacity(move || if small.get() { 0.0_f32 } else { 1.0 })
        .translate_y(move || px(if small.get() { RISE } else { 0.0 }))
        .pointer_events(move || {
            if small.get() {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        })
        .transition()
        .duration(OPENS_MS)
        .ease_out()
        .children(hints(thread, begins))
        .children(notices(thread))
        .child(voice::strip(thread))
        .child(
            view()
                .w_full()
                .h(move || px(typed.get() + 2.0 * PADDING_Y))
                .flex_row()
                .items_end()
                // The cells stay one bar high at the bottom as the field
                // grows upward with its text.
                .child(
                    view()
                        .h(px(CELLS_HEIGHT))
                        .flex_row()
                        .flex_shrink_0()
                        .child(menus::model(thread, spoken, setup))
                        .child(menus::permission(thread, permissions)),
                )
                .child(field(thread, typed, begins))
                .child(
                    view()
                        .h(px(CELLS_HEIGHT))
                        .flex_row()
                        .flex_shrink_0()
                        .child(attach_cell(thread))
                        .child(voice::mic_cell(thread))
                        .child(other_cell(thread))
                        // Under the cell that sends.
                        .child(view().w(px(BAR_CELL_WIDTH)).flex_shrink_0()),
                ),
        );
    let dock = view()
        .w_full()
        .flex_shrink_0()
        .justify_end()
        // Over the room the compact line keeps: opening it never moves what
        // is above.
        .style_when(over, |s| {
            s.absolute().left(px(0.0)).right(px(0.0)).bottom(px(0.0))
        })
        .style_when(small, |s| s.h(px(compact::HEIGHT)))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .on_mouse_enter(move |event: &MouseEvent| {
            // Not while a tab or a split is dragged over it.
            if event.pressed_button.is_none() {
                point(true);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| point(false))
        .child(when(compacts, move || compact(thread)))
        .child(whole)
        // One cell for both forms, always in the same place: it is where
        // the pointer finds it, whether the composer has opened yet or not.
        // Folded, only the light shows; the cell opens with the rest.
        .child(
            view()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .h(move || {
                    px(if small.get() {
                        compact::HEIGHT - CHROME_BORDER_WIDTH
                    } else {
                        CELLS_HEIGHT
                    })
                })
                .opacity(move || if small.get() { 0.0_f32 } else { 1.0 })
                .pointer_events(move || {
                    if small.get() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .transition()
                .duration(OPENS_MS)
                .ease_out()
                .child(send_cell(thread)),
        );
    let room = when(over, || {
        view()
            .w_full()
            .h(px(compact::HEIGHT))
            .flex_shrink_0()
            .pointer_events(PointerEvents::None)
    });
    [room.into_element(), dock.into_element()]
}

/// The strips over a field: what is to be known of what is written, what waits
/// to be sent, and what goes with the message.
pub(in crate::shell) fn notices(thread: ThreadId) -> [AnyElement; 7] {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let outlived = store.select(move |model| subagents::outlived(model, thread));
    let waits = store.select(move |model| subagents::waited_for(model, thread));
    let refused = store.select(move |model| commands::refused(model, thread));
    let goes = store.select(move |model| aim::line(model, thread));
    [
        dynamic(move || {
            let still = match outlived.get()? {
                Permission::Full => "has full access",
                Permission::Edit | Permission::Ask => "edits without asking",
            };
            let says = format!("What works here now still {still}, until it ends.");
            Some(strip(says).border_b_1().border_color(border))
        })
        .into_element(),
        when(waits, move || {
            strip("Sent once the subagents are done, as the permission or the limit changed.")
                .border_b_1()
                .border_color(border)
        })
        .into_element(),
        dynamic(move || {
            refused
                .get()
                .map(|why| strip(why).border_b_1().border_color(border))
        })
        .into_element(),
        dynamic(move || {
            let aim::Line { says, held_back } = goes.get()?;
            // Enter sends nothing on a phone.
            let says = if phone::is_drawn() {
                says.replace("Enter now", "Send now").into()
            } else {
                says
            };
            let line = if held_back {
                warning_strip(says)
            } else {
                strip(says)
            };
            Some(line.border_b_1().border_color(border))
        })
        .into_element(),
        limit(thread),
        queue(thread),
        attached(thread),
    ]
}

/// What is written to an agent that another one handed work to: how it works
/// is not the user's to choose, so there is a field and the cell that sends.
pub(super) fn telling(thread: ThreadId) -> View {
    let typed = signal(line_height());
    let begins = signal(0.0);
    let line = view()
        .w_full()
        .h(move || px(typed.get() + 2.0 * PADDING_Y))
        .flex_row()
        .items_end()
        .child(field(thread, typed, begins))
        .child(
            view()
                .h(px(CELLS_HEIGHT))
                .flex_shrink_0()
                .child(send_cell(thread)),
        );
    view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .children(hints(thread, begins))
        .child(attached(thread))
        .child(line)
}

/// What more is asked about a thread, on its side: with what that runs with.
pub(super) fn asking(thread: ThreadId) -> View {
    view()
        .w_full()
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(queue(thread))
        .child(telling(thread).border_t(px(0.0)))
}

/// Lets files be chosen to go with the message.
fn attach_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    cell(Icon::Attach, "Attach files", Tone::Quiet, move || {
        store.attach(thread);
    })
}

/// What the last cell of a composer does.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Sends {
    Nothing,
    Message,
    /// To a thread that works.
    While(Sending),
    Stop,
}

impl Sends {
    pub(in crate::shell) fn of(model: &Model, thread: ThreadId) -> Self {
        if can_send(model, thread) {
            let ways = steering::ways(model, thread);
            ways.first().map_or(Self::Message, |way| Self::While(*way))
        } else if model.threads.get(&thread).is_some_and(|of| {
            of.status.in_turn() && (of.parent.is_none() || of.is_side_questions())
        }) {
            Self::Stop
        } else {
            Self::Nothing
        }
    }

    pub(in crate::shell) const fn looks(self) -> (Icon, &'static str, Tone) {
        match self {
            Self::Nothing => (Icon::Send, "Send", Tone::Quiet),
            Self::Message => (Icon::Send, "Send", Tone::Accent),
            Self::While(way) => {
                let (icon, label, _) = told(way);
                (icon, label, Tone::Accent)
            }
            Self::Stop => (Icon::Stop, "Stop", Tone::Danger),
        }
    }

    pub(in crate::shell) const fn message(self, thread: ThreadId) -> ThreadMessage {
        match self {
            Self::Stop => ThreadMessage::Stopped(thread),
            _ => ThreadMessage::Sent(thread),
        }
    }
}

/// Whether there is something to send in the thread.
fn can_send(model: &Model, thread: ThreadId) -> bool {
    model.can_send(thread) || speech::can_send(model, thread)
}

/// How a message to a thread that works goes, and what the cell that sends it
/// so says of that.
const fn told(way: Sending) -> (Icon, &'static str, &'static str) {
    match way {
        Sending::Steer => (Icon::Steer, "Steer", "Send it into the turn that runs"),
        Sending::Queue => (Icon::Queue, "Queue", "Send it once the turn ends"),
    }
}

/// Sends what is typed the other way than a mere Enter does, where there are
/// two.
fn other_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { written, .. } = store.composer(thread);
    let other = store.select(move |model| {
        let ways = steering::ways(model, thread);
        ways.get(1).copied().filter(|_| can_send(model, thread))
    });
    let pressed = store.select(|model| keys(model, Action::SendOther));
    dynamic(move || {
        let (icon, label, does) = told(other.get()?);
        let send = move || {
            store.dispatch(Message::Threads(ThreadMessage::SentOther(thread)));
            written.set(false);
        };
        let says = move || SharedString::from(format!("{does} \u{b7} {}", pressed.get()));
        Some(cell(icon, label, Tone::Quiet, send).tooltip(hint(says)))
    })
}

/// Sends what is typed; stops the turn that runs while nothing is, unless
/// the tab has another cell for that.
fn send_cell(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { written, .. } = store.composer(thread);
    let sends = store.select(move |model| Sends::of(model, thread));
    dynamic(move || {
        let sends = sends.get();
        let (icon, label, tone) = sends.looks();
        let cell = cell(icon, label, tone, move || {
            store.dispatch(Message::Threads(sends.message(thread)));
            written.set(false);
        });
        match sends {
            Sends::While(way) => cell.tooltip(hint(format!("{} \u{b7} Enter", told(way).2))),
            _ => cell,
        }
        .into_element()
    })
}

/// A cell at the end of a composer, with its left edge.
fn cell(
    icon: Icon,
    label: &'static str,
    tone: Tone,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    chrome_button(icon, BAR_ICON_SIZE, label, tone, on_press)
        .w(px(BAR_CELL_WIDTH))
        .border_l_1()
        .border_color(move || theme().border)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_makes_room_while_the_agent_works_and_not_while_words_are_wanted() {
        let compact = |status| makes_room(status, false, WhileWorking::Compact);
        assert!(compact(Status::Running) && compact(Status::AwaitsApproval));
        for status in [
            Status::Idle,
            Status::Done,
            Status::Failed { seen: true },
            Status::AwaitsAnswer,
        ] {
            assert!(!compact(status), "{status:?}");
        }
        assert!(!makes_room(
            Status::AwaitsApproval,
            true,
            WhileWorking::Compact
        ));
        assert!(!makes_room(Status::Running, false, WhileWorking::Full));
    }
}
