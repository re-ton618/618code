//! What is told of a turn that ended: over its answer a row for all that was
//! done in it, which unfolds that, and under it what came of it and what it
//! took.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::copy::copy_cell;
use super::row::{
    self, COLUMN_GAP, Line, Loudness, Mark, Outcome, TIME_WIDTH, end_padding, height, mark_cell,
    mark_column, outcome_cell, still_height, text_size, took, whole,
};
use crate::agent::{Spent, TurnOutcome};
use crate::model::chat::{self, Message as ChatMessage};
use crate::model::conversation::EntryKind;
use crate::model::settings::{Figure, Figures};
use crate::model::thread::Draft;
use crate::model::threads::Message as ThreadMessage;
use crate::model::turns::{self, ChangedFile, Work};
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::{Here, here, phone};
use crate::speed::Speed;
use crate::ui::{Icon, accent_button, hint, pressable};
use crate::{format, theme as tokens};

fn failed_line_height() -> f32 {
    phone::size(16.0, 20.0)
}

fn cells_height() -> f32 {
    phone::size(32.0, 48.0)
}

/// Lines added and removed in all of `files`.
fn lines(files: &[ChangedFile]) -> Outcome {
    let sum = |figure: fn(&ChangedFile) -> u32| files.iter().map(figure).sum();
    Outcome::Changed(sum(|file| file.added), sum(|file| file.removed))
}

fn counted(count: usize, one: &str, more: &str) -> SharedString {
    let what = if count == 1 { one } else { more };
    format!("{count} {what}").into()
}

fn chevron(unfolded: bool) -> Mark {
    let icon = if unfolded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    Mark::Of(icon, Loudness::Quiet)
}

/// What was done in the turn that begins with `first`, in short. Pressed, it
/// calls `flip`, which unfolds the entries of it under this row.
pub(super) fn work(thread: ThreadId, first: EntryId, flip: impl Fn() + 'static) -> View {
    let Here { store, .. } = here();
    let Some(work) = store.peek(|model| turns::work(model, thread, first)) else {
        return view();
    };
    let Work {
        took: time,
        steps,
        said,
        changed,
    } = work;
    // It only answered, and was told more before its turn was over.
    let done = match steps {
        0 => counted(said, "answer", "answers"),
        _ => counted(steps, "step", "steps"),
    };
    let unfolded = store.select(move |model| turns::unfolded(model, thread, first));
    let says = SharedString::from(format!("Worked for {}", took(time)));
    let quiet = |says: SharedString| {
        whole(text(says))
            .text_size(px(text_size()))
            .number_of_lines(1)
            .text_color(tokens::text_faint)
    };
    let row = button()
        .w_full()
        .flex_row()
        .items_center()
        .h(px(height() + tokens::CHROME_BORDER_WIDTH))
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(unfolded, |s| s.bg(move || theme().card));
    view().w_full().child(
        pressable!(row, card)
            .accessibility_label(says.clone())
            .on_press(flip)
            .child(mark_cell(height(), move || chevron(unfolded.get())))
            .child(
                whole(text(says))
                    .flex_shrink_0()
                    .text_size(px(text_size()))
                    .number_of_lines(1)
                    .text_color(move || theme().muted_foreground),
            )
            .child(quiet(done).flex_1().min_w(px(0.0)).ml(px(COLUMN_GAP)))
            .when(!changed.is_empty(), |row| {
                row.child(quiet(counted(changed.len(), "file", "files")).ml(px(COLUMN_GAP)))
                    // In the column the other rows have theirs in.
                    .child(
                        outcome_cell(lines(&changed))
                            .mr(px(phone::size(end_padding() + TIME_WIDTH, end_padding()))),
                    )
            }),
    )
}

/// The end of a turn: what came of it where that is not its answer, and its
/// figures.
pub(super) fn end(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let failed = store.peek(|model| {
        let entry = model.threads.get(&thread)?.conversation.get(id)?;
        match &entry.kind {
            EntryKind::TurnEnd {
                outcome: TurnOutcome::Failed(why),
                ..
            } => Some(why.clone()),
            _ => None,
        }
    });
    let end = view().w_full();
    let end = match failed {
        Some(why) => end.child(failure(thread, id, why)),
        None => end,
    };
    end.child(figures(thread, id))
}

/// When the turn ended and what it took, as far as Settings has it shown, the
/// first figure the one that is missed most: those a narrow pane has no room
/// for are left out from the end. With what it changed it unfolds the files. At its end the answer can
/// be copied.
fn figures(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let ended = store.peek(|model| {
        let entry = model.threads.get(&thread)?.conversation.get(id)?;
        let EntryKind::TurnEnd {
            outcome,
            took,
            spent,
        } = &entry.kind
        else {
            return None;
        };
        let stopped = *outcome == TurnOutcome::Stopped;
        Some((stopped, *took, *spent))
    });
    let turn = store.peek(|model| model.threads.get(&thread)?.conversation.turn_of(id));
    let Some(((stopped, time, spent), turn)) = ended.zip(turn) else {
        return view();
    };
    let work = store.peek(|model| turns::work(model, thread, turn.first));
    // The row of its work has the time, where there is one.
    let timed = work.is_some();
    let changed = work.map(|work| work.changed).unwrap_or_default();
    let changes = !changed.is_empty();
    let files = changes.then(|| counted(changed.len(), "file", "files"));
    let at = store.entry(thread, id, |entry| entry.at);
    let moment = store.moment(move || at.get());
    let shown = store.select(|model| model.settings.figures);
    // It changes as a day ends, and the time is no longer today's.
    let says = computed(move || {
        let mut says: Vec<SharedString> = Vec::new();
        if stopped {
            says.push("Stopped".into());
        }
        if !timed {
            says.push(took(time));
        }
        let shown = shown.get();
        if shown.show(Figure::Time) {
            says.push(moment.get());
        }
        says.extend(told(spent, shown));
        says.extend(files.clone());
        says
    });

    let label = move || {
        says.with(|says| match &says[..] {
            [] => SharedString::from("Turn"),
            says => format!("Turn: {}", says.join(", ")).into(),
        })
    };
    let ended = hint(move || {
        let ended = format!("Ended {}", store.date(at.get()));
        let speed = how_fast(spent.speed).map(|speed| format!("\n{speed}"));
        SharedString::from(ended + &speed.unwrap_or_default())
    });
    let unfolded = store.select(move |model| chat::unfolded(model, thread, id));
    let mark = view()
        .w(px(mark_column()))
        .flex_shrink_0()
        .when(changes, |cell| {
            cell.child(mark_cell(height(), move || chevron(unfolded.get())))
        });
    // What does not fit goes to a second line, which is out of sight.
    let figures = view()
        .flex_1()
        .min_w(px(0.0))
        .h(px(height()))
        .pr(px(end_padding()))
        .flex_row()
        .flex_wrap()
        .overflow_hidden()
        .child(dynamic(move || {
            let says = says.get().into_iter().enumerate();
            says.map(|(at, says)| {
                // That it was stopped is more than a figure.
                let loudness = if stopped && at == 0 {
                    Loudness::Quiet
                } else {
                    Loudness::Faint
                };
                figure(says, at == 0).text_color(move || loudness.color())
            })
            .collect::<Vec<_>>()
        }));
    let row = view()
        .w_full()
        .h(px(height() + tokens::CHROME_BORDER_WIDTH))
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border);
    let row = if changes {
        let cell = button().flex_1().min_w(px(0.0)).h_full().flex_row();
        row.child(
            pressable!(cell, card)
                .accessibility_label(label)
                .tooltip(ended)
                .on_press(move || store.dispatch(Message::Chat(ChatMessage::Flipped(thread, id))))
                .child(mark)
                .child(figures),
        )
    } else {
        row.child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .role(AccessibilityRole::Text)
                .label(label)
                .tooltip(ended)
                .child(mark)
                .child(figures),
        )
    };
    let answer = move || store.peek(|model| turns::answer(model, thread, id));
    let copy = (!answer().is_empty()).then(|| copy_cell("Copy answer", answer));
    view().w_full().child(row.children(copy)).child(when(
        move || changes && unfolded.get(),
        move || files_changed(&changed),
    ))
}

/// What is told of `spent`, of what is to be `shown`: nothing where nothing is
/// known.
fn told(spent: Spent, shown: Figures) -> Vec<SharedString> {
    let Spent {
        given,
        cached,
        written,
        cost,
        speed,
    } = spent;
    let mut says = Vec::new();
    let tokens = shown.show(Figure::Tokens);
    if tokens && given + written > 0 {
        says.push(format!("{} in", format::count(given)).into());
        says.push(format!("{} out", format::count(written)).into());
    }
    if shown.show(Figure::Cost) && cost > 0.0 {
        says.push(format::dollars(cost));
    }
    if shown.show(Figure::Speed) {
        says.extend(speed.a_second().map(|of| format!("{of} tokens/s").into()));
    }
    if shown.show(Figure::First) {
        says.extend(
            speed
                .to_first()
                .map(|of| format!("{of} to first token").into()),
        );
    }
    if tokens && cached > 0 {
        says.push(format!("{}% cached", cached * 100 / given).into());
    }
    says
}

/// How fast the requests of a turn were answered, and of how many that is the
/// average: none where it is not known.
fn how_fast(speed: Speed) -> Option<String> {
    let rate = speed.a_second().map(|of| format!("{of} tokens a second"));
    let first = speed.to_first().map(|of| format!("{of} to the first"));
    let mut says: Vec<_> = rate.into_iter().chain(first).collect();
    match speed.requests() {
        0 => return None,
        1 => {}
        requests => says.push(format!("the average of its {requests} requests")),
    }
    Some(says.join(", "))
}

/// A figure, after a dot but for the first: it goes with its dot.
fn figure(says: SharedString, first: bool) -> Text {
    let says = if first {
        says
    } else {
        format!(" \u{b7} {says}").into()
    };
    text(says)
        .text_size(px(text_size()))
        // It is as tall as its row, which does not grow with the system's text.
        .line_height(move || px(height() / font_scale()))
        .number_of_lines(1)
        .flex_shrink_0()
        .tabular_nums()
}

/// The files a turn changed, under its last row and in its columns.
fn files_changed(files: &[ChangedFile]) -> AnyElement {
    let file = |file: &ChangedFile| {
        let line = Line {
            mark: Mark::Of(Icon::File, Loudness::Faint),
            target: file.path.clone(),
            code: true,
            outcome: Outcome::Changed(file.added, file.removed),
            ..Line::default()
        };
        row::plain(computed(move || line.clone())).bg(move || theme().card)
    };
    view()
        .w_full()
        .children(files.iter().map(file).collect::<Vec<_>>())
        .into_element()
}

/// That a turn failed, and why; while nothing came after it, once more too.
fn failure(thread: ThreadId, id: EntryId, why: SharedString) -> View {
    let Here { store, .. } = here();
    let retry = store.select(move |model| chat::retry(model, thread, id));
    view().w_full().child(dynamic(move || {
        let prompt = retry.get();
        let why = why.clone();
        untracked(|| match prompt {
            Some(prompt) => can_retry(thread, why, prompt),
            None => {
                let line = Line {
                    mark: Mark::Of(Icon::Close, Loudness::Bad),
                    verb: "Failed".into(),
                    note: why,
                    ..Line::default()
                };
                row::plain(computed(move || line.clone()))
            }
        })
    }))
}

/// Why something failed, all of it.
pub(in crate::shell) fn failed(why: SharedString) -> View {
    view()
        .w_full()
        .flex_row()
        .pr(px(end_padding()))
        .bg(tokens::failed_tint)
        .border_b_1()
        .border_color(move || theme().border)
        .child(mark_cell(still_height(), || {
            Mark::Of(Icon::Close, Loudness::Bad)
        }))
        .child(
            text(why)
                .flex_1()
                .min_w(px(0.0))
                .py(px((still_height() - failed_line_height()) / 2.0))
                .text_size(px(text_size()))
                .line_height(px(failed_line_height()))
                .select_text()
                .text_color(move || theme().destructive),
        )
}

fn can_retry(thread: ThreadId, why: SharedString, prompt: Draft) -> View {
    let Here { store, .. } = here();
    let again = move || {
        let prompted = ThreadMessage::Prompted(thread, prompt.clone());
        store.dispatch(Message::Threads(prompted));
    };
    view().w_full().child(failed(why)).child(
        view()
            .w_full()
            .h(px(cells_height() + tokens::CHROME_BORDER_WIDTH))
            .flex_row()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                accent_button("Retry", again)
                    .border_r_1()
                    .border_color(move || theme().border),
            ),
    )
}
