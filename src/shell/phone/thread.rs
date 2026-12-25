//! The page of a thread: its bar, what was said in it, what waits for the user,
//! and the message box. The conversation is the desktop's
//! ([`crate::shell::chat`]); what a finger needs larger is so there.
//!
//! ```text
//! │ ‹ │ Fix the login            │⚠ 3│ ⋯ │  52
//! │   │ Running 1m 23s · harbor  │   │   │
//! │ the conversation                      │
//! │ what waits: about it, Allow once …    │
//! │ the message box                       │
//! ```

use nsh_base::theme;
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::bar::{State, back_cell, bar, icon_cell, next_cell, state};
use super::menu::{self, row};
use super::rows::tells;
use super::{BAR_TEXT_MOST, PADDING, SMALL_SIZE, TEXT_SIZE, composer, limit, setup};
use crate::format;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, Status, ThreadId, select, spending, subagents, turns};
use crate::shell::chat::{self, approval};
use crate::shell::parts::quiet_color;
use crate::shell::{Here, here};
use crate::ui::{Icon, strip};

/// How tall the line under the title is, to its letters: what hangs under them
/// is not to be cut.
const SMALL_LINE: f32 = 1.35;
/// How tall the page is before it is laid out.
const DOWN: f32 = 700.0;
/// In a shorter one, as over the keyboard of a phone that lies on its side, the
/// message box has the room of the bar.
const WITH_BAR: f32 = 200.0;

pub(super) fn page(thread: ThreadId) -> View {
    let down = signal(DOWN);
    let tall = computed(move || down.get() >= WITH_BAR);
    view()
        .flex_1()
        .min_h(px(0.0))
        .on_layout(move |frame: &Bounds<Points>| down.set(frame.size.height.0))
        .child(when(tall, move || the_bar(thread)))
        .child(chat::said(thread, true, || {
            let says = view().flex_1().child(strip("Nothing said yet."));
            says.into_element()
        }))
        .child(approval::waits(thread, down.read_only()))
        .child(composer::composer(thread))
}

fn the_bar(thread: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, thread));
    let time = store.time_of(thread);
    let status = computed(move || line.with(|line| line.status));
    // Without the computer nobody knows how it goes on.
    let away = store.select(|model| match state(model) {
        State::Threads { .. } => None,
        State::Looking => Some("Connecting\u{2026}"),
        State::Away(_) => Some("Offline"),
        State::Refused => Some("Not paired"),
    });
    let does = move || {
        if let Some(away) = away.get() {
            return away.into();
        }
        let state = line.with(|line| line.state());
        let gap = if status.get() == Status::Running {
            " "
        } else {
            " \u{b7} "
        };
        SharedString::from(format!("{state}{gap}{}", time.get()))
    };
    let color = move || match status.get() {
        _ if away.get().is_some() => theme().muted_foreground,
        Status::Failed { .. } => theme().destructive,
        status => quiet_color(status),
    };
    let small = |says: Text| {
        says.text_size(px(SMALL_SIZE))
            .line_height(LineHeight::Multiple(SMALL_LINE))
            .max_font_size_multiplier(BAR_TEXT_MOST)
            .number_of_lines(1)
    };
    let title = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .px(px(PADDING))
        .role(AccessibilityRole::Header)
        .child(
            text(move || line.with(|line| line.title.clone()))
                .text_size(px(TEXT_SIZE))
                .max_font_size_multiplier(BAR_TEXT_MOST)
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
        // The folder's name is there whole or not at all: where it has no room
        // it goes to a second line, which is out of sight.
        .child(
            view()
                .w_full()
                .h(move || px(SMALL_SIZE * SMALL_LINE * font_scale().min(BAR_TEXT_MOST)))
                .flex_row()
                .flex_wrap()
                .overflow_hidden()
                .child(
                    small(text(does))
                        .max_w(relative(1.0))
                        .flex_shrink_0()
                        .tabular_nums()
                        .text_color(color),
                )
                .child(
                    small(text(move || {
                        let project = line.with(|line| line.project.clone());
                        SharedString::from(format!(" \u{b7} {project}"))
                    }))
                    .flex_shrink_0()
                    .text_color(move || theme().muted_foreground),
                ),
        );
    let sheet = menu::sheet();
    bar()
        .child(back_cell())
        .child(title)
        .child(next_cell(thread))
        .child(icon_cell(Icon::More, "What to do with it", move || {
            let title = line.with_untracked(|line| line.title.clone());
            sheet.open(title, move || rows(here, thread));
        }))
}

/// The menu of the thread: the turn to stop, which the message box does while
/// nothing is typed there, its last answer to take along, how it is put out of
/// the way, what it runs with and what that came to.
fn rows(here: Here, thread: ThreadId) -> View {
    let store = here.store;
    let answered = store.peek(|model| !turns::last_answer(model, thread).is_empty());
    let copy = move || {
        let answer = store.peek(|model| turns::last_answer(model, thread));
        drop(set_clipboard_text(answer));
    };
    let told = move |name, read: fn(&Model, ThreadId) -> Option<SharedString>| {
        let value = store.select(move |model| read(model, thread));
        when(
            move || value.with(Option::is_some),
            move || tells(name, computed(move || value.get().unwrap_or_default())),
        )
    };
    let runs = store.peek(|model| select::status(model, thread).in_turn());
    let stop = move || here.dispatch(Message::Threads(ThreadMessage::Stopped(thread)));
    view()
        .when(runs, |rows| rows.child(row("Stop", stop)))
        .when(answered, |rows| {
            rows.child(row("Copy the last answer", copy))
        })
        .child(menu::thread_rows(here, thread))
        .child(setup::rows(thread))
        .child(limit::of_thread(thread))
        .child(told("Context", context))
        .child(told("Cost", cost))
        .child(told("Subagents at work", |model, thread| {
            let (working, _) = subagents::counts(model, thread);
            (working > 0).then(|| working.to_string().into())
        }))
}

fn context(model: &Model, thread: ThreadId) -> Option<SharedString> {
    let share = select::context_share(model, thread)?;
    let used = model.threads.get(&thread)?.context_used;
    let used = format::count(used.into());
    Some(format!("{used} tokens \u{b7} {:.0}%", share * 100.0).into())
}

fn cost(model: &Model, thread: ThreadId) -> Option<SharedString> {
    let (all, last) = spending::cost(model, thread)?;
    let last = format!("last turn {}", format::dollars(last));
    Some(match all {
        Some(all) => format!("{} \u{b7} {last}", format::dollars(all)).into(),
        None => last.into(),
    })
}
