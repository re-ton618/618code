//! The list of threads, which every way back ends at: the everything bar, what
//! is wrong while something is, what waits for the user with its answers in
//! place, then the threads by folder as the sidebar of the desktop has them,
//! but in each the one used last first ([`chrome::used_last_first`]), and at its end what was put out of the way.

mod row;
mod shelf;
mod waiting;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::rows::{note, warning, wide};
use super::{BAR_TEXT_MOST, CELL_HEIGHT, PADDING, SMALL_SIZE, bar};
use crate::model::chrome::{self, Group, Message as ChromeMessage, Section};
use crate::model::computer::{self, Line, Message as ComputerMessage};
use crate::model::threads::Message as ThreadMessage;
use crate::model::updates::{self, Answer};
use crate::model::{Message, Model, ThreadId, WindowId, unkept};
use crate::shell::sidebar::shelves;
use crate::shell::{Here, here, release};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, accent_button, caption, chrome_button, pressable};

const GAP: f32 = 10.0;
const CHEVRON_SIZE: f32 = 12.0;
const ADD_ICON_SIZE: f32 = 16.0;

/// The page, scrolled to where it `was`.
pub(super) fn page(was: Stored<f32>) -> View {
    let here = here();
    let Here { store, window } = here;
    let sections =
        store.select(move |model| chrome::used_last_first(model, chrome::sections(model, window)));
    let shelves = store.select(move |model| shelves(model, window));
    let searches = store.select(move |model| chrome::searches(model, window));
    let waits = store.select(move |model| {
        // What is searched for is in the folders' rows.
        if chrome::searches(model, window) {
            return Vec::new();
        }
        chrome::group(model, Group::Waiting)
    });
    let folders = store.select(|model| !model.projects.is_empty());
    let nothing = store.select(move |model| nothing(model, window));

    let list = element_ref();
    let at = was.get();
    if at > 0.0 {
        request_animation_frame(move |_| list.scroll_to(point(px(0.0), px(at)), false));
    }
    let start = move || {
        here.dispatch(Message::Threads(ThreadMessage::Started {
            window,
            profile: None,
            project: None,
        }));
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar::everything())
        .child(trouble())
        .child(newer())
        .child(
            scroll()
                .element_ref(&list)
                .flex_1()
                .min_h(px(0.0))
                // The line of its last row is under that of the cell that follows.
                .mb(px(-CHROME_BORDER_WIDTH))
                .keyboard_taps(KeyboardTaps::Handled)
                .on_scroll(move |event: &ScrollEvent| {
                    was.replace(event.offset.y.0);
                })
                .child(dynamic(move || {
                    let says = nothing.get()?;
                    Some(untracked(|| note(says).into_element()))
                }))
                .child(waiting::waiting(waits))
                .child(each(
                    sections,
                    |section: &Section| section.project,
                    move |section, _| folder(section, waits),
                ))
                .child(each(
                    shelves,
                    |shelf| *shelf,
                    |shelf, _| shelf::shelf(shelf.get_untracked()),
                )),
        )
        .child(when(
            move || folders.get() && !searches.get(),
            move || wide(Some(Icon::Add), "New thread", start),
        ))
}

/// What is said where there is nothing to list.
fn nothing(model: &Model, window: WindowId) -> Option<SharedString> {
    if chrome::searches(model, window) {
        let none = chrome::sections(model, window).is_empty() && shelves(model, window).is_empty();
        return none.then(|| "No threads found.".into());
    }
    if !model.projects.is_empty() {
        return None;
    }
    let name = bar::computers_name(model);
    let line = model.computer.as_ref().map(|of| &of.line);
    Some(match line {
        None | Some(Line::There(_)) => {
            format!("There are no folders yet. Add one in 618code on {name}.").into()
        }
        Some(_) => format!("Your threads are here once {name} is there.").into(),
    })
}

/// Something that is wrong, and what the user can do about it.
#[derive(Debug, Clone, PartialEq)]
enum Trouble {
    Refused(SharedString),
    /// It is not there, and what is on its way to it.
    Away(SharedString),
    Says(SharedString),
}

fn whats_wrong(model: &Model) -> Option<Trouble> {
    let name = bar::computers_name(model);
    match model.computer.as_ref().map(|of| &of.line) {
        Some(Line::Refused) => Some(Trouble::Refused(
            format!("{name} does not let this phone in any more. Pair the two again.").into(),
        )),
        Some(Line::Away { why, .. }) => {
            let why = why.trim_end_matches('.');
            let told = match computer::on_its_way(model) {
                0 => "What you do here reaches it once it is back.".to_owned(),
                1 => "What you did reaches it once it is back.".to_owned(),
                count => format!("The {count} things you did reach it once it is back."),
            };
            let says = format!("{why}. {told}");
            Some(Trouble::Away(says.into()))
        }
        _ => {
            let is_behind = computer::is_behind(model).map(Into::into);
            is_behind.or_else(|| unkept::told(model)).map(Trouble::Says)
        }
    }
}

fn trouble() -> impl IntoElement {
    let Here { store, .. } = here();
    let wrong = store.select(whats_wrong);
    dynamic(move || {
        let wrong = wrong.get()?;
        Some(untracked(|| match wrong {
            Trouble::Away(says) => note(says).bg(move || theme().card).into_element(),
            Trouble::Says(says) => warning(says).into_element(),
            Trouble::Refused(says) => view()
                .w_full()
                .flex_shrink_0()
                .child(warning(says))
                .child(
                    accent_button("Pair again", move || {
                        store.dispatch(Message::Computer(ComputerMessage::Forgotten));
                    })
                    .w_full()
                    .h(px(CELL_HEIGHT))
                    .justify_center()
                    .border_b_1()
                    .border_color(move || theme().border),
                )
                .into_element(),
        }))
    })
}

/// A newer version of the app, until the user has it or does not want it.
fn newer() -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let there = store.select(|model| updates::told(model).is_some());
    let waits = store.select(|model| updates::answers(model).contains(&Answer::Get));
    let says = store.select(release::says);
    let row = move || {
        view()
            .w_full()
            .h(px(CELL_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .flex_row()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                pressable!(button().flex_1().min_w(px(0.0)).h_full(), background)
                    .flex_row()
                    .items_center()
                    .gap(px(GAP))
                    .px(px(PADDING))
                    .accessibility_label(move || says.get())
                    .on_press(move || release::answer(here, Answer::Get))
                    .child(
                        Icon::Update
                            .view(ADD_ICON_SIZE)
                            .text_color(move || theme().primary),
                    )
                    .child(
                        text(move || says.get())
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(SMALL_SIZE))
                            .number_of_lines(1)
                            .text_color(move || theme().primary),
                    ),
            )
            .child(
                chrome_button(
                    Icon::Close,
                    ADD_ICON_SIZE,
                    "Ignore this version",
                    Tone::Quiet,
                    move || release::answer(here, Answer::Ignore),
                )
                .w(px(CELL_HEIGHT))
                .border_l_1()
                .border_color(move || theme().border),
            )
    };
    when(there, move || {
        when(waits, row).otherwise(move || note(move || says.get()).bg(move || theme().card))
    })
}

/// A folder: its header, which folds its threads away and begins one, and
/// their rows but for those of `above`, which are listed before all folders.
fn folder(section: ReadSignal<Section>, above: Memo<Vec<ThreadId>>) -> View {
    let Here { store, window } = here();
    let id = section.with_untracked(|section| section.project);
    let name = computed(move || section.with(|section| section.name.clone()));
    let folded = computed(move || section.with(|section| section.folded));
    let press = move || store.dispatch(Message::Chrome(ChromeMessage::ProjectPressed(id)));
    let start = move || {
        store.dispatch(Message::Threads(ThreadMessage::Started {
            window,
            profile: None,
            project: Some(id),
        }));
    };
    view()
        .w_full()
        .child(
            header(folded, name, None, press).child(
                chrome_button(
                    Icon::Add,
                    ADD_ICON_SIZE,
                    "New thread here",
                    Tone::Quiet,
                    start,
                )
                .w(px(CELL_HEIGHT))
                .border_l_1()
                .border_color(move || theme().border),
            ),
        )
        .child(each(
            move || {
                let mut threads = section.with(|section| section.threads.clone());
                above.with(|above| threads.retain(|thread| !above.contains(thread)));
                threads
            },
            |thread| *thread,
            move |thread, _| row::row(thread.get_untracked()),
        ))
}

/// The header of a folder or a shelf, whose cell folds what is under it away
/// and counts who is `waiting` there meanwhile, where nothing else tells.
fn header(
    folded: Memo<bool>,
    name: Memo<SharedString>,
    waiting: Option<Memo<usize>>,
    on_press: impl Fn() + 'static,
) -> View {
    let chevron = |icon: Icon| icon.view(CHEVRON_SIZE).text_color(tokens::text_faint);
    view()
        .w_full()
        .h(px(CELL_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            fold(folded, name, on_press)
                .child(
                    when(folded, move || chevron(Icon::ChevronRight))
                        .otherwise(move || chevron(Icon::ChevronDown)),
                )
                .child(
                    text(move || name.get())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(SMALL_SIZE))
                        .max_font_size_multiplier(BAR_TEXT_MOST)
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .text_color(move || theme().muted_foreground),
                )
                .children(waiting.map(|waiting| {
                    when(
                        move || waiting.get() > 0,
                        move || {
                            caption(
                                move || SharedString::from(format!("{} waiting", waiting.get())),
                                SMALL_SIZE,
                            )
                            .max_font_size_multiplier(BAR_TEXT_MOST)
                            .flex_shrink_0()
                            .text_color(tokens::warning)
                        },
                    )
                })),
        )
}

fn fold(
    folded: Memo<bool>,
    name: Memo<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING));
    pressable!(cell, background)
        .accessibility_label(move || {
            let what = if folded.get() { "Expand" } else { "Collapse" };
            SharedString::from(format!("{what} {}", name.get()))
        })
        .on_press(on_press)
}
