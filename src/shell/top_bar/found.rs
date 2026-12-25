//! What the search finds, under its cell: the threads that are called so, at
//! once, and then the messages that say it, as they are found.
//!
//! ```text
//! │ ■ Fix login                             Running │  40
//! │   harbor                                        │
//! ├─────────────────────────────────────────────────┤
//! │ IN CONVERSATIONS                     Searching… │  24
//! │ ■ Move sessions to Redis                     2h │  40
//! │   You: …keep the session in Redis, and         │
//! ```

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use crate::model::select::{self, ThreadLine};
use crate::model::{Model, Status, ThreadId, WindowId, chrome, search};
use crate::search::Hit;
use crate::shell::Here;
use crate::shell::parts::{quiet_color, status_mark};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{caption, strip, tag};

const MAX_HEIGHT: f32 = 402.0;
const ROW_HEIGHT: f32 = 40.0;
const PADDING: f32 = 10.0;
const TITLE_SIZE: f32 = 11.0;
const LINE_SIZE: f32 = 10.0;
/// The header over the messages, its line included.
const HEADER_HEIGHT: f32 = 24.0 + CHROME_BORDER_WIDTH;

/// Something found, which a press opens.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Found {
    /// A thread that is called so.
    Thread(ThreadId),
    /// A message that says it.
    Said(Box<Hit>),
}

/// All that is found in the window so far, in the order it is listed.
pub(super) fn all(model: &Model, window: WindowId) -> Vec<Found> {
    let threads = chrome::found(model, window).into_iter().map(Found::Thread);
    let said = search::hits(model, window).into_iter();
    threads
        .chain(said.map(|hit| Found::Said(Box::new(hit))))
        .collect()
}

/// What was found, the picked one in the accent.
pub(super) fn results(
    here: Here,
    found: Memo<Vec<Found>>,
    picked: Signal<usize>,
    open: impl Fn(Found) + Copy + 'static,
) -> View {
    let Here { store, window } = here;
    let looks = store.select(move |model| search::looks(model, window));
    let missed = store.select(move |model| search::missed(model, window));
    let none = computed(move || found.with(Vec::is_empty));
    let is_thread = |found: &Found| matches!(found, Found::Thread(_));
    // How many of them are threads: the messages come after.
    let threads = computed(move || {
        found.with(|found| found.iter().take_while(|found| is_thread(found)).count())
    });
    let has_said = computed(move || found.with(Vec::len) > threads.get());
    let list = element_ref();
    // The picked one stays in sight.
    effect(move || {
        let at = picked.get();
        let header = if at < threads.get() {
            0.0
        } else {
            HEADER_HEIGHT
        };
        let bottom = (at + 1) as f32 * ROW_HEIGHT + header;
        let past = (bottom - MAX_HEIGHT).max(0.0);
        list.scroll_to(point(px(0.0), px(past)), false);
    });
    let rows = move |of_threads: bool| {
        let rows = computed(move || {
            let from = if of_threads { 0 } else { threads.get() };
            let to = if of_threads {
                threads.get()
            } else {
                usize::MAX
            };
            found.with(|found| {
                let rows = found.iter().cloned().enumerate();
                rows.filter(|(at, _)| (from..to).contains(at))
                    .collect::<Vec<_>>()
            })
        });
        each(
            rows,
            |(_, found)| match found {
                Found::Thread(thread) => (*thread, None),
                Found::Said(hit) => (hit.thread, Some(hit.number)),
            },
            move |row, _| {
                let at = computed(move || row.with(|(at, _)| *at));
                let is_picked = computed(move || at.get() == picked.get());
                let drawn = match row.get_untracked().1 {
                    Found::Thread(thread) => called(here, thread, is_picked),
                    Found::Said(first) => {
                        let hit = computed(move || match row.get().1 {
                            Found::Said(hit) => *hit,
                            // Its key is a message's.
                            Found::Thread(_) => (*first).clone(),
                        });
                        said(here, hit, is_picked)
                    }
                };
                drawn
                    .on_mouse_enter(move |_: &MouseEvent| picked.set(at.get_untracked()))
                    .on_press(move || open(row.get_untracked().1))
            },
        )
    };
    let nothing = move || {
        if looks.get() {
            "Searching\u{2026}"
        } else {
            "No threads found."
        }
    };
    view()
        .w_full()
        .role(AccessibilityRole::List)
        .label("Threads found")
        .child(when(none, move || {
            strip(move || SharedString::from(nothing()))
        }))
        .child(
            scroll()
                .element_ref(&list)
                .w_full()
                .max_h(px(MAX_HEIGHT))
                .child(rows(true))
                .child(when(
                    move || has_said.get() || (looks.get() && !none.get()),
                    move || header(looks),
                ))
                .child(rows(false)),
        )
        .child(when(
            move || missed.get() > 0,
            move || {
                strip(move || {
                    SharedString::from(match missed.get() {
                        1 => "1 conversation could not be read.".to_owned(),
                        missed => format!("{missed} conversations could not be read."),
                    })
                })
            },
        ))
}

/// Over the messages, and whether more of them may come.
fn header(looks: Memo<bool>) -> View {
    view()
        .w_full()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(tag("IN CONVERSATIONS").flex_1())
        .child(when(looks, || {
            caption("Searching\u{2026}", LINE_SIZE).text_color(tokens::text_faint)
        }))
}

/// A row that tells of a thread: its mark, `over` something else of it, and
/// what is at the end.
fn row(status: Memo<Status>, picked: Memo<bool>, over: [Text; 2], end: Text) -> ButtonElement {
    let [title, line] = over;
    button()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(PADDING))
        .px(px(PADDING))
        .style_when(picked, |s| s.bg(tokens::chosen_tint))
        .active(|s| s.bg(move || theme().border))
        .selected(picked)
        .child(status_mark(move || status.get()))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    title
                        .text_size(px(TITLE_SIZE))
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
                    line.text_size(px(LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            end.flex_shrink_0()
                .text_size(px(LINE_SIZE))
                .number_of_lines(1),
        )
}

/// A thread that is called so: its title over its project, and its status at
/// the end.
fn called(Here { store, .. }: Here, id: ThreadId, picked: Memo<bool>) -> ButtonElement {
    let line = store.select(move |model| select::line(model, id));
    let of = move |read: fn(&ThreadLine) -> SharedString| move || line.with(read);
    let status = computed(move || line.with(|line| line.status));
    let over = [
        text(of(|line| line.title.clone())),
        text(of(|line| line.project.clone())),
    ];
    let end =
        text(of(|line| line.status.label().into())).text_color(move || quiet_color(status.get()));
    row(status, picked, over, end).accessibility_label(of(|line| line.title.clone()))
}

/// A message that says it: the title of its thread over the line, and when it
/// was at the end.
fn said(Here { store, .. }: Here, hit: Memo<Hit>, picked: Memo<bool>) -> ButtonElement {
    let id = hit.with_untracked(|hit| hit.thread);
    let whose = store.select(move |model| search::whose(model, id));
    let status = store.select(move |model| select::status(model, id));
    let title = move || whose.with(|(title, _)| title.clone());
    let ago = store.ago(move || hit.with(|hit| hit.at));
    let when = move || {
        if whose.with(|(_, archived)| *archived) {
            SharedString::from(format!("Archived \u{b7} {}", ago.get()))
        } else {
            ago.get()
        }
    };
    let line = text("").child(dynamic(move || {
        hit.with(|hit| {
            let (mark, line) = (hit.mark.clone(), hit.line.as_str());
            let whose = if hit.users { "You: " } else { "" };
            [
                text(format!("{whose}{}", &line[..mark.start])),
                text(line[mark.clone()].to_owned())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().primary),
                text(line[mark.end..].to_owned()),
            ]
            .map(IntoElement::into_element)
            .into_iter()
            .collect::<Vec<_>>()
        })
    }));
    let end = text(when)
        .tabular_nums()
        .text_color(move || theme().muted_foreground);
    row(status, picked, [text(title), line], end).accessibility_label(move || {
        let line = hit.with(|hit| hit.line.clone());
        SharedString::from(format!("{}: {line}", title()))
    })
}
