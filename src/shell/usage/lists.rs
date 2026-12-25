//! The lists of the Usage tab: what the most was used for first, each with
//! its share of the first's. A long one is cut until it is asked for.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{cost_or_unknown, dollars, grouped};
use crate::format;
use crate::ledger::Entry;
use crate::model::tabs::Kind;
use crate::model::usage::{self, List, Message as UsageMessage};
use crate::model::{Message, ThreadId};
use crate::shell::here;
use crate::theme as tokens;
use crate::ui::{ROW_HEIGHT, button, hint, pressable, section_title, strip};

/// A line, its own bottom line included: a name over what it is.
const LINE_HEIGHT: f32 = 41.0;
const PADDING: f32 = 10.0;
const RANK_WIDTH: f32 = 28.0;
const NAME_SIZE: f32 = 11.0;
const DETAIL_SIZE: f32 = 10.0;
const NAME_GAP: f32 = 1.0;
const SHARE_WIDTH: f32 = 64.0;
const SHARE_HEIGHT: f32 = 3.0;
const FIGURES_WIDTH: f32 = 96.0;
/// How many lines a list has until it is unfolded, and the most it has then.
const CUT: usize = 8;
const MOST: usize = 200;

/// What a line of a list shows.
#[derive(Clone)]
struct Line {
    name: SharedString,
    detail: SharedString,
    /// Of the first line's.
    share: f32,
    figure: String,
    under: String,
    sessions: Vec<SharedString>,
}

/// What was used for each of `entries`, by its cost. One that may be long
/// is a `list` that can be unfolded.
pub(super) fn costs(title: &'static str, list: Option<List>, entries: &[Entry]) -> View {
    // Where no cost is known the tokens tell which is more.
    let by_cost = entries.first().is_some_and(|first| first.sum.cost > 0);
    let size = |entry: &Entry| {
        if by_cost {
            entry.sum.cost
        } else {
            entry.sum.tokens.all()
        }
    };
    let highest = entries.first().map_or(1, size).max(1);
    let line = |entry: &Entry| Line {
        name: entry.name.clone(),
        detail: entry.detail.clone(),
        share: size(entry) as f32 / highest as f32,
        figure: cost_or_unknown(&entry.sum),
        under: format!("{} tokens", format::count(entry.sum.tokens.all())),
        sessions: entry.sessions.clone(),
    };
    let rest: u64 = entries.iter().skip(MOST).map(|entry| entry.sum.cost).sum();
    let rest =
        (entries.len() > MOST).then(|| format!("{} more, {}", entries.len() - MOST, dollars(rest)));
    section(title, list, entries.iter().take(MOST).map(line), rest)
}

/// How often each tool was used.
pub(super) fn tools(tools: &[(SharedString, u32)]) -> View {
    let highest = tools.first().map_or(1, |&(_, count)| count.max(1));
    let line = |(name, count): &(SharedString, u32)| Line {
        name: name.clone(),
        detail: SharedString::default(),
        share: *count as f32 / highest as f32,
        figure: grouped((*count).into()),
        under: if *count == 1 { "time" } else { "times" }.to_owned(),
        sessions: Vec::new(),
    };
    let lines = tools.iter().take(MOST).map(line);
    section("Tools", Some(List::Tools), lines, None)
}

/// The lines under their title; nothing without any.
fn section(
    title: &'static str,
    list: Option<List>,
    lines: impl Iterator<Item = Line>,
    rest: Option<String>,
) -> View {
    let here = here();
    let border = move || theme().border;
    let mut lines = lines.zip(1..);
    let first: Vec<_> = lines
        .by_ref()
        .take(if list.is_some() { CUT } else { usize::MAX })
        .map(|(line, rank)| ranked(rank, line))
        .collect();
    let more: Vec<(Line, usize)> = lines.collect();
    let section = view().w_full().flex_shrink_0();
    if first.is_empty() {
        return section;
    }
    let section = section.child(section_title(title)).children(first);
    let (Some(list), false) = (list, more.is_empty()) else {
        return section;
    };
    let count = CUT + more.len();
    let unfolded = here
        .store
        .select(move |model| usage::is_unfolded(model, list));
    let fold = move |label: String| {
        button(label, move || {
            here.dispatch(Message::Usage(UsageMessage::ListPressed(list)));
        })
        .w_full()
        .h(px(ROW_HEIGHT))
        .border_b_1()
        .border_color(border)
    };
    section.child(
        when(
            move || unfolded.get(),
            move || {
                view()
                    .w_full()
                    .children(more.iter().map(|(line, rank)| ranked(*rank, line.clone())))
                    .children(
                        rest.clone()
                            .map(|rest| strip(rest).border_b_1().border_color(border)),
                    )
                    .child(fold(format!("Show the first {CUT}")))
            },
        )
        .otherwise(move || fold(format!("Show all {count}"))),
    )
}

/// A line. That of a thread of this app opens it, and has the name it has
/// there: the app may call it something else than the agent does.
fn ranked(rank: usize, line: Line) -> AnyElement {
    if line.sessions.is_empty() {
        return drawn(rank, &line, None);
    }
    let sessions = line.sessions.clone();
    let thread = here()
        .store
        .select(move |model| usage::thread(model, &sessions));
    dynamic(move || {
        let thread = thread.get();
        untracked(|| drawn(rank, &line, thread))
    })
    .into_element()
}

/// Its place, its name over what it is, its share and its figures.
fn drawn(rank: usize, line: &Line, thread: Option<(ThreadId, SharedString)>) -> AnyElement {
    let here = here();
    let border = move || theme().border;
    let (thread, name) = match thread {
        Some((thread, title)) => (Some(thread), title),
        None => (None, line.name.clone()),
    };
    let said = format!("{rank}. {name}: {}, {}", line.figure, line.under);
    let one = |says: SharedString, size: f32| text(says).text_size(px(size)).number_of_lines(1);
    let detail = (!line.detail.is_empty()).then(|| {
        one(line.detail.clone(), DETAIL_SIZE).text_color(move || theme().muted_foreground)
    });
    let names = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .gap(px(NAME_GAP))
        .px(px(PADDING))
        .tooltip(hint(if line.detail.is_empty() {
            name.clone()
        } else {
            format!("{name}\n{}", line.detail).into()
        }))
        .child(
            one(name, NAME_SIZE)
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
        .children(detail);
    let share = view()
        .w(px(SHARE_WIDTH))
        .h(px(SHARE_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().border)
        .child(
            view()
                .h_full()
                .w(relative(line.share.clamp(0.0, 1.0)))
                .bg(move || theme().primary),
        );
    let figures = view()
        .w(px(FIGURES_WIDTH))
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .items_end()
        .px(px(PADDING))
        .gap(px(NAME_GAP))
        .child(
            one(line.figure.clone().into(), NAME_SIZE)
                .tabular_nums()
                .text_color(move || theme().foreground),
        )
        .child(
            one(line.under.clone().into(), DETAIL_SIZE)
                .tabular_nums()
                .text_color(move || theme().muted_foreground),
        );
    let content = view()
        .w_full()
        .h(px(LINE_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .border_b_1()
        .border_color(border)
        .child(
            view().w(px(RANK_WIDTH)).flex_shrink_0().items_end().child(
                one(rank.to_string().into(), NAME_SIZE)
                    .tabular_nums()
                    .text_color(tokens::text_faint),
            ),
        )
        .child(names)
        .child(share)
        .child(figures);
    match thread {
        Some(thread) => {
            let row = nsh_base::button().w_full();
            pressable!(row, card)
                .accessibility_label(format!("Open {said}"))
                .on_press(move || here.show(Kind::Thread(thread)))
                .child(content)
                .into_element()
        }
        None => content
            .role(AccessibilityRole::Text)
            .label(said)
            .into_element(),
    }
}
