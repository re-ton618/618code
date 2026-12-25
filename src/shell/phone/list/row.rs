//! A thread in the list: its title and since when, and under them what it does
//! or the last line it said, where there is one. One that waits is tinted yellow,
//! one that finished green, and what rests has no mark. A long press opens its menu
//! ([`menu::of_thread`]).

use nsh_base::{ButtonElement, button, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use crate::model::aside::{self, Message as AsideMessage};
use crate::model::select::{self, ThreadLine};
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, Status, ThreadId, news};
use crate::shell::parts::{quiet_color, status_mark};
use crate::shell::phone::{PADDING, ROW_HEIGHT, SMALL_SIZE, TEXT_SIZE, menu};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, pressable};

const PADDING_Y: f32 = 8.0;
/// Between a title and what comes after it, and between the two lines.
const GAP: f32 = 8.0;
const LINE_GAP: f32 = 3.0;
pub(super) const LINE_HEIGHT: f32 = 1.35;
const MARK_SIZE: f32 = 13.0;
const ICON_SIZE: f32 = 16.0;

/// The cell of a row that opens the thread: `says` in all of its room, which
/// has the thread's menu under a long press.
pub(super) fn opens(here: Here, id: ThreadId, says: View) -> ButtonElement {
    let sheet = menu::sheet();
    let cell = button().flex_1().min_w(px(0.0));
    // It hears of the long press alone, so the press stays the cell's.
    pressable!(cell, card).child(
        says.flex_1()
            .w_full()
            .min_h(px(ROW_HEIGHT - 1.0))
            .justify_center()
            .gap(px(LINE_GAP))
            .px(px(PADDING))
            .py(px(PADDING_Y))
            .on_long_press(move || {
                haptic(Haptic::Selection);
                menu::of_thread(here, sheet, id);
            }),
    )
}

/// A row with nothing in it yet.
pub(super) fn frame() -> View {
    view()
        .w_full()
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(move || theme().border)
}

/// A cell at a row's end, as wide as a row is tall.
pub(super) fn cell(
    icon: Icon,
    label: &'static str,
    tone: Tone,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    chrome_button(icon, ICON_SIZE, label, tone, on_press)
        .w(px(ROW_HEIGHT))
        .border_l_1()
        .border_color(move || theme().border)
}

/// The first line of a row: `title`, the quiet marks after it, that of what it
/// does, and `time`.
pub(super) fn first_line(
    id: ThreadId,
    title: Text,
    status: Memo<Status>,
    time: Option<Memo<SharedString>>,
) -> View {
    let mark = |is: fn(&Model, ThreadId) -> bool, icon: Icon, says: &'static str| {
        let shown = here().store.select(move |model| is(model, id));
        when(shown, move || {
            view()
                .flex_shrink_0()
                .role(AccessibilityRole::Image)
                .label(says)
                .child(icon.view(MARK_SIZE).text_color(tokens::text_faint))
        })
    };
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .child(
            title
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1),
        )
        .child(mark(news::is_muted, Icon::Muted, "Muted"))
        .child(mark(select::is_drafted, Icon::Edit, "Unsent message"))
        .child(status_mark(move || status.get()))
        .children(time.map(|time| {
            text(move || time.get())
                .flex_shrink_0()
                .text_size(px(SMALL_SIZE))
                .number_of_lines(1)
                .tabular_nums()
                .text_color(move || quiet_color(status.get()))
        }))
}

pub(super) fn second_line(says: Memo<SharedString>) -> Text {
    text(move || says.get())
        .line_height(LineHeight::Multiple(LINE_HEIGHT))
        .text_size(px(SMALL_SIZE))
        .number_of_lines(1)
}

pub(super) fn row(id: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let line = store.select(move |model| select::line(model, id));
    let title = move || line.with(|line: &ThreadLine| line.title.clone());
    let status = computed(move || line.with(|line| line.status));
    let last = store.last_line(id);
    let typed = store.select(move |model| select::typed_first(model, id));
    let says = computed(move || {
        let doing = line.with(|line| line.doing.clone());
        if let Some(typed) = typed.get() {
            return typed;
        }
        match status.get() {
            // That it rests is told by its color.
            Status::Idle => last.get(),
            Status::Done => Some(last.get())
                .filter(|last| !last.is_empty())
                .unwrap_or(doing),
            _ => doing,
        }
    });
    let some = computed(move || says.with(|says| !says.is_empty()));
    let done = computed(move || status.get() == Status::Done);
    let waits = computed(move || status.get().awaits_user());

    let named = text(title)
        .style_when(
            move || waits.get() || done.get(),
            |s| s.font_weight(FontWeight::SEMIBOLD),
        )
        .text_color(move || match status.get() {
            Status::Done => tokens::success(),
            Status::Idle => theme().muted_foreground,
            _ => theme().foreground,
        });
    let open = opens(
        here,
        id,
        view()
            .child(first_line(id, named, status, Some(store.time_of(id))))
            .child(when(some, move || {
                second_line(says).text_color(move || match status.get() {
                    Status::AwaitsApproval | Status::AwaitsAnswer => tokens::warning(),
                    Status::Failed { .. } => theme().destructive,
                    Status::Done => tokens::success(),
                    _ => theme().muted_foreground,
                })
            })),
    )
    .accessibility_label(title)
    .on_press(move || here.show(Kind::Thread(id)));
    frame()
        .style_when(waits, |s| s.bg(tokens::loud_warning_tint))
        .style_when(done, |s| s.bg(tokens::finished_tint))
        .child(open)
        .child(when(done, move || quick(here, id)))
}

/// The two cells that put one that finished out of the way at once.
fn quick(here: Here, id: ThreadId) -> View {
    // They go as a turn begins, so this is what the user sees of it.
    let seen = here.store.peek(|model| aside::seen(model, id));
    view()
        .flex_shrink_0()
        .flex_row()
        .child(cell(Icon::Check, "Settle", Tone::Quiet, move || {
            here.dispatch(Message::Aside(AsideMessage::Settled(id, seen)));
        }))
        .child(cell(Icon::Close, "Archive", Tone::Danger, move || {
            here.dispatch(Message::Threads(ThreadMessage::Archived(id)));
        }))
}
