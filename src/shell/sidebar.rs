//! The thread sidebar: every thread, by project, and there by what it is to
//! the user now ([`chrome::Group`]). What waits for the user is to be seen
//! from across the room: its row is tinted and says what it asks or, while
//! its project is folded away, is counted in the project's header. What
//! finished is tinted too, more quietly, until it was looked at. (Its
//! frame, its width and whether it shows are [`super`]'s.) What is out of
//! the way comes after all projects ([`aside`]).

mod aside;
mod quick;

pub(super) use aside::{shelves, when_of};

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::parts::{BAR_ICON_SIZE, MARK_SIZE, STRIP_HEIGHT, quiet_color, status_mark};
use super::phone;
use super::run_command::{self, run_command};
use super::thread_menu::thread_menu;
use super::{Here, here};
use crate::model::chrome::{self, Message as ChromeMessage, Section};
use crate::model::keybinds::Action;
use crate::model::news;
use crate::model::projects::{self, Message as ProjectMessage, Purpose};
use crate::model::select::{self, ThreadLine};
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, ProjectId, Status, ThreadId};
use crate::store::Store;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{
    Icon, Popup, Tone, accent_button, anchored_popup, caption, chrome_button, hint, menu_divider,
    menu_note, menu_row, pressable, strip, subject_menu, tag,
};

const PADDING: f32 = 10.0;
/// Between a title and the marks after it, and a header's chevron and name.
const MARK_GAP: f32 = 8.0;
/// A project's header, and a thread's row, their lines included.
const HEADER_HEIGHT: f32 = 29.0;
const ROW_HEIGHT: f32 = 41.0;
const COUNT_TEXT_SIZE: f32 = 10.0;
/// From this width on the sidebar's header has room for how many threads wait
/// in words, beside its title.
const SPOKEN_FROM: f32 = 230.0;
const CHEVRON_SIZE: f32 = 10.0;
const ADD_ICON_SIZE: f32 = 10.0;
const TITLE_SIZE: f32 = 11.0;
const LINE_SIZE: f32 = 10.0;
fn small_mark_size() -> f32 {
    phone::size(10.0, 13.0)
}

/// The threads of each project under its name.
pub(super) fn sidebar() -> impl IntoElement {
    let Here { store, window } = here();
    let sections = store.select(move |model| chrome::sections(model, window));
    let empty = store.select(|model| model.projects.is_empty());
    let shelves = store.select(move |model| shelves(model, window));
    let none = computed(move || {
        sections.with(Vec::is_empty) && shelves.with(Vec::is_empty) && !empty.get()
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(header())
        .child(when(none, || strip("No threads found.")))
        .child(when(empty, no_folders))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(each(
                    sections,
                    |section: &Section| section.project,
                    |section, _| project(section),
                ))
                .child(each(
                    shelves,
                    |shelf| *shelf,
                    |shelf, _| aside::shelf(shelf.get_untracked()),
                )),
        )
}

/// Where to begin: agents work in folders.
fn no_folders() -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    view()
        .w_full()
        .child(
            strip("Add a folder for your agents to work in.")
                .border_b_1()
                .border_color(border),
        )
        .child(
            accent_button("Add a folder", move || add_folder(store))
                .w_full()
                .h(px(ROW_HEIGHT))
                .border_b_1()
                .border_color(border),
        )
}

fn add_folder(store: Store) {
    store.dispatch(Message::Projects(ProjectMessage::Wanted(Purpose::List)));
}

/// "2 waiting", as the headers say it, or the number alone where it is not
/// `spoken`.
fn waiting_count(waiting: Memo<usize>, spoken: impl Fn() -> bool + 'static) -> Text {
    let says = move || match (waiting.get(), spoken()) {
        (count, true) => SharedString::from(format!("{count} waiting")),
        (count, false) => SharedString::from(count.to_string()),
    };
    caption(says, COUNT_TEXT_SIZE)
        .flex_shrink_0()
        .text_color(tokens::warning)
}

/// The sidebar's own header, in line with the tabs': how many threads wait,
/// where a press shows the next of them, and the way to all agents at once.
fn header() -> View {
    let here = here();
    let Here { store, window } = here;
    let border = move || theme().border;
    let waiting = store.select(|model| select::counts(model).waiting);
    let width = signal(SPOKEN_FROM);
    let next = when(
        move || waiting.get() > 0,
        move || {
            let next = button()
                .h_full()
                .flex_shrink_0()
                .justify_center()
                .px(px(PADDING))
                .border_l_1()
                .border_color(border)
                .bg(tokens::loud_warning_tint);
            pressable!(next, background)
                .accessibility_label("Show the next thread that needs you")
                .tooltip(hint("Show the next thread that needs you"))
                .on_press(move || store.press(window, Action::NextWaiting))
                .child(waiting_count(waiting, move || width.get() >= SPOKEN_FROM))
        },
    );
    view()
        .w_full()
        .h(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .px(px(PADDING))
                .justify_center()
                .child(tag("THREADS")),
        )
        .child(next)
        .child(
            chrome_button(
                Icon::AddFolder,
                BAR_ICON_SIZE,
                "Add a folder",
                Tone::Quiet,
                move || add_folder(store),
            )
            .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .border_l_1()
            .border_color(border),
        )
        .child(
            chrome_button(
                Icon::Agents,
                BAR_ICON_SIZE,
                "Show all agents",
                Tone::Quiet,
                move || here.show(Kind::Agents),
            )
            .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .border_l_1()
            .border_color(border),
        )
}

/// A project: its header, which folds its threads away, and their rows.
fn project(section: ReadSignal<Section>) -> impl IntoElement {
    let id = section.with_untracked(|section| section.project);
    let Here { store, .. } = here();
    let popup = Popup::new();
    let header = subject_menu(project_header(id, section), move |rows| {
        let rows = rows
            .child(menu_row("Run command\u{2026}", move || popup.open()))
            .child(menu_row("Add a folder\u{2026}", move || add_folder(store)));
        let trust = store.peek(|model| model.project(id)?.trust.clone());
        let rows = rows.when_some(trust, |rows, trust| {
            // As the folder is now, there is a question only if it brings some.
            let label = match trust.runs {
                true => "Stop trusting its own code",
                false => "Ask about its own code again",
            };
            rows.child(menu_row(label, move || {
                store.dispatch(Message::Projects(ProjectMessage::AskAgain(id)));
            }))
        });
        // Its threads would have nowhere to work.
        if store.peek(|model| projects::can_remove(model, id)) {
            let label = match store.peek(|model| projects::archived(model, id)) {
                0 => "Remove this folder".to_owned(),
                1 => "Remove this folder and 1 archived thread".to_owned(),
                count => format!("Remove this folder and {count} archived threads"),
            };
            rows.child(menu_row(label, move || {
                store.dispatch(Message::Projects(ProjectMessage::Removed(id)));
            }))
        } else if store.peek(|model| projects::looks_empty(model, id)) {
            let why = if store.peek(|model| projects::has_unread(model, id)) {
                "It has threads of a newer 618code, so it stays."
            } else {
                "It has settled or snoozed threads, so it stays."
            };
            rows.child(menu_divider())
                .child(menu_note(why, || theme().muted_foreground))
        } else {
            rows
        }
    });
    let header = view().w_full().child(header).child(anchored_popup(
        popup,
        run_command::WIDTH,
        Placement::Bottom,
        move || run_command(popup, id).into_element(),
    ));
    view().w_full().child(header).child(each(
        move || section.with(|section| section.threads.clone()),
        |thread| *thread,
        move |thread, _| row(thread.get_untracked()),
    ))
}

fn project_header(id: ProjectId, section: ReadSignal<Section>) -> View {
    let Here { store, window } = here();
    let border = move || theme().border;
    let name = computed(move || section.with(|section| section.name.clone()));
    let folded = computed(move || section.with(|section| section.folded));
    let waiting = computed(move || section.with(|section| section.waiting));
    let press = move || store.dispatch(Message::Chrome(ChromeMessage::ProjectPressed(id)));
    let fold = fold_cell(folded, name, press).child(when(
        move || waiting.get() > 0,
        move || waiting_count(waiting, || true),
    ));
    view()
        .w_full()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(border)
        .child(fold)
        .child(
            chrome_button(
                Icon::Add,
                ADD_ICON_SIZE,
                "New thread here",
                Tone::Quiet,
                move || {
                    store.dispatch(Message::Threads(ThreadMessage::Started {
                        window,
                        profile: None,
                        project: Some(id),
                    }));
                },
            )
            .w(px(HEADER_HEIGHT))
            .border_l_1()
            .border_color(border),
        )
}

/// The cell of a header that folds what is under it away: a chevron, then
/// what is there.
fn fold_cell(
    folded: Memo<bool>,
    name: Memo<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let chevron = move |icon: Icon| {
        icon.view(CHEVRON_SIZE)
            .text_color(tokens::text_faint)
            .group_hover(|s| s.text_color(move || theme().foreground))
    };
    let fold = button()
        .group()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .gap(px(MARK_GAP))
        .px(px(PADDING));
    pressable!(fold, background)
        .accessibility_label(move || {
            let what = if folded.get() { "Expand" } else { "Collapse" };
            SharedString::from(format!("{what} {}", name.get()))
        })
        .on_press(on_press)
        .child(
            view()
                .w(px(MARK_SIZE))
                .flex_shrink_0()
                .items_center()
                .child(
                    when(folded, move || chevron(Icon::ChevronRight))
                        .otherwise(move || chevron(Icon::ChevronDown)),
                ),
        )
        .child(
            tag(move || SharedString::from(name.get().to_uppercase()))
                .flex_1()
                .min_w(px(0.0)),
        )
}

/// The quiet marks after a thread's title: the user is not told of it, and
/// its message box holds something unsent while that is not in front.
pub(super) fn marks(id: ThreadId) -> [AnyElement; 2] {
    let mark = |is: fn(&Model, ThreadId) -> bool, icon: Icon, says: &'static str| {
        let shown = here().store.select(move |model| is(model, id));
        when(shown, move || {
            view()
                .flex_shrink_0()
                .role(AccessibilityRole::Image)
                .label(says)
                .tooltip(hint(says))
                .child(icon.view(small_mark_size()).text_color(tokens::text_faint))
        })
        .into_element()
    };
    [
        mark(news::is_muted, Icon::Muted, "Muted"),
        mark(select::is_drafted, Icon::Edit, "Unsent message"),
    ]
}

/// A thread: its title with how long it is at it, before that a mark while
/// it is at work or needs a look, and under them what it does, or asks. What
/// finished and was not looked at stands out from what is at rest by its
/// colors alone. The cells that put one at rest away ([`quick`]) lie over the
/// end of the second line, whose text makes room for them.
fn row(id: ThreadId) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let kind = Kind::Thread(id);
    let line = store.select(move |model| select::line(model, id));
    let of = move |read: fn(&ThreadLine) -> SharedString| move || line.with(read);
    let status = computed(move || line.with(|line| line.status));
    let time = store.time_of(id);
    let focused = here.focused();
    let chosen = computed(move || focused.get() == Some(kind));
    let waits = computed(move || status.get().awaits_user());
    let done = computed(move || status.get() == Status::Done);

    let pointed = signal(false);
    let has_keyboard = signal(false);
    let me = element_ref();
    me.on_focus_in(move || has_keyboard.set(true));
    me.on_focus_out(move || has_keyboard.set(false));
    let offers = computed(move || {
        let looked_at = chosen.get() || pointed.get() || has_keyboard.get();
        !status.get().in_turn() && (done.get() || looked_at)
    });

    let title = text(of(|line| line.title.clone()))
        .flex_1()
        .min_w(px(0.0))
        .text_size(px(TITLE_SIZE))
        .number_of_lines(1)
        .style_when(
            move || waits.get() || done.get(),
            |s| s.font_weight(FontWeight::SEMIBOLD),
        )
        .text_color(move || {
            if chosen.get() {
                theme().primary
            } else if status.get() == Status::Idle {
                theme().muted_foreground
            } else {
                theme().foreground
            }
        });
    let said = text(of(|line| {
        if line.status.in_turn() || line.status.failed() {
            line.doing.clone()
        } else {
            format!("{} \u{b7} {}", line.agent, line.doing).into()
        }
    }))
    .text_size(px(LINE_SIZE))
    .number_of_lines(1)
    .mr(move || px(if offers.get() { quick::ROOM } else { 0.0 }))
    .text_color(move || match status.get() {
        Status::AwaitsApproval | Status::AwaitsAnswer => tokens::warning(),
        Status::Failed { .. } => theme().destructive,
        Status::Done => tokens::success(),
        _ => theme().muted_foreground,
    });

    let open = button().w_full().h_full().justify_center().px(px(PADDING));
    let open = pressable!(open, card)
        .selected(chosen)
        .accessibility_label(of(|line| line.title.clone()))
        .tooltip(hint(of(|line| {
            format!("{}\n{} \u{b7} {}", line.title, line.agent, line.doing).into()
        })))
        .on_press(move || here.show(kind))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(MARK_GAP))
                .child(title)
                .children(marks(id))
                .child(status_mark(move || status.get()))
                .child(
                    text(move || time.get())
                        .flex_shrink_0()
                        .text_size(px(LINE_SIZE))
                        .number_of_lines(1)
                        .tabular_nums()
                        .text_color(move || quiet_color(status.get())),
                ),
        )
        .child(said);
    let row = view()
        .element_ref(&me)
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .relative()
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        // The one in front asks there already.
        .style_when(
            move || waits.get() && !chosen.get(),
            |s| s.bg(tokens::loud_warning_tint),
        )
        .style_when(
            move || done.get() && !chosen.get(),
            |s| s.bg(tokens::finished_tint),
        )
        // Under the cells too, which lie beside what is pressed.
        .transition_colors()
        .hover(|s| s.bg(move || theme().card))
        .on_mouse_enter(move |_: &MouseEvent| pointed.set(true))
        .on_mouse_leave(move |_: &MouseEvent| pointed.set(false))
        .child(open)
        .child(when(offers, move || quick::cells(here, id)));
    subject_menu(row, thread_menu(here, id))
}
