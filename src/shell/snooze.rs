//! The panel where the user picks how long a thread is snoozed: a day in the
//! month, a time of day, and when that is in words.
//!
//! ```text
//! ┌──────────────────────────┐
//! │ SNOOZE UNTIL             │  28
//! │ <     December 2026    > │  36
//! │ Mo Tu We Th Fr Sa Su     │  32 a week
//! │ …                        │
//! │ Time  │ 09:00            │  36
//! │ Tomorrow, 09:00          │
//! │ Cancel     │ Snooze      │  36
//! └──────────────────────────┘
//! ```

use nsh_base::{
    CalendarEntry, CalendarItemKind, Date, Matcher, TimeOfDay, calendar, theme, time_field,
};
use nsh_core::prelude::*;

use super::thread_menu::STAYS;
use super::{Here, here};
use crate::model::aside::{self, Message as AsideMessage, Seen, times};
use crate::model::{Message, ThreadId, select};
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{
    Icon, ROW_HEIGHT, accent_button, button, edged, label_column_row, section_title, strip,
    warning_strip, window_panel,
};

const WIDTH: f32 = 300.0;
const MAX_HEIGHT: f32 = 480.0;
const PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;
const TAG_TEXT_SIZE: f32 = 9.0;
const ARROW_SIZE: f32 = 11.0;
/// The weeks begin on a Monday, as the menu's "Monday" is the next one's.
const MONDAY: u32 = 1;
const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The panel, while the model has it open over this window.
pub(super) fn picker() -> impl IntoElement {
    let here = here();
    let thread = here
        .store
        .select(move |model| aside::picking(model, here.window));
    dynamic(move || {
        let (thread, seen) = thread.get()?;
        Some(untracked(|| panel(here, thread, seen).into_element()))
    })
}

fn panel(Here { store, .. }: Here, thread: ThreadId, seen: Seen) -> impl IntoElement {
    let tell = move |message| store.dispatch(Message::Aside(message));
    let close = move || tell(AsideMessage::PickingEnded);
    let (day, time) = times::first_pick(Store::epoch());
    let (day, time) = (signal(day), signal(time));
    let until = computed(move || times::at(day.get(), time.get()));
    let clock = store.clock();
    // What it says goes on with the time: it may pass while this is open.
    let later = computed(move || {
        clock.get();
        let now = Store::epoch();
        let until = until.get().filter(|&until| until > now)?;
        Some(times::said(until, now))
    });
    let stays = store.select(move |model| aside::stays(model, thread, seen));
    let snooze = move || {
        if let (Some(until), true) = (until.get_untracked(), later.get_untracked().is_some()) {
            tell(AsideMessage::Snoozed(thread, until, seen));
        }
    };
    let title = store.peek(|model| select::line(model, thread).title);
    let border = move || theme().border;

    let days = calendar()
        .value(move || Date::Single(Some(day.get())))
        .on_change(move |picked: &Date| {
            if let Date::Single(Some(picked)) = picked {
                day.set(*picked);
            }
        })
        .first_day_of_week(MONDAY)
        .disabled_matcher(Matcher::Interval {
            before: Some(times::local(Store::epoch()).date_naive()),
            after: None,
        })
        .previous_accessibility_label("Previous month")
        .next_accessibility_label("Next month")
        .header_class("h-[37px] flex-row border-b border-border")
        .row_class("h-8 flex-row")
        .item_class(
            // The arrows are square; the days share their row.
            "group h-full min-w-9 items-center justify-center hover:bg-card active:bg-border \
             text-foreground selected:bg-primary/10 selected:text-primary disabled:opacity-40",
        )
        .render_item(item);
    let clock_time = view()
        .flex_1()
        .h_full()
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .border_l_1()
        .border_color(border)
        .child(
            time_field()
                .value(move || Some(TimeOfDay(time.get())))
                .on_change(move |picked: &TimeOfDay| time.set(picked.0))
                .accessibility_label(Some("Time".into()))
                .segment_class("px-1 focus:bg-primary/10"),
        );
    let panel = move |width: Memo<f32>, height: Memo<f32>| {
        view()
            .w(move || px(width.get()))
            .max_h(move || px(height.get()))
            .bg(move || theme().background)
            .border_1()
            .border_color(border)
            .child(section_title("Snooze until"))
            .child(strip(title).border_b_1().border_color(border))
            .child(
                scroll()
                    .flex_shrink(1.0)
                    .min_h(px(0.0))
                    .child(days.w_full()),
            )
            .child(label_column_row("Time").border_t_1().child(clock_time))
            .child(dynamic(move || {
                Some(match later.get() {
                    _ if stays.get() => warning_strip(STAYS),
                    Some(later) => strip(format!("Back {later}")),
                    None => warning_strip("That time is over. Pick a later one."),
                })
            }))
            .child(
                view()
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flex_shrink_0()
                    .flex_row()
                    .border_t_1()
                    .border_color(border)
                    .child(button("Cancel", close).flex_1().justify_center())
                    .child(
                        edged(accent_button("Snooze", snooze))
                            .flex_1()
                            .justify_center(),
                    ),
            )
    };
    window_panel("Snooze until", close, (WIDTH, MAX_HEIGHT), panel)
}

/// What an item of the calendar shows.
fn item(entry: &CalendarEntry) -> AnyElement {
    let says = |says: String| text(says).text_size(px(TEXT_SIZE)).number_of_lines(1);
    let arrow = |icon: Icon| {
        icon.view(ARROW_SIZE)
            .text_color(move || theme().muted_foreground)
    };
    let of = |names: &[&str], at: i32| names[at as usize].to_owned();
    match entry.kind {
        CalendarItemKind::Previous => arrow(Icon::ChevronLeft).into_element(),
        CalendarItemKind::Next => arrow(Icon::ChevronRight).into_element(),
        CalendarItemKind::Weekday => says(of(&WEEKDAYS, entry.value))
            .text_size(px(TAG_TEXT_SIZE))
            .text_color(tokens::text_faint)
            .into_element(),
        CalendarItemKind::MonthToggle | CalendarItemKind::Month => {
            says(of(&MONTHS, entry.value - 1)).into_element()
        }
        CalendarItemKind::Year | CalendarItemKind::YearToggle => {
            says(entry.value.to_string()).tabular_nums().into_element()
        }
        CalendarItemKind::Day => {
            let outside = entry.outside;
            says(entry.value.to_string())
                .tabular_nums()
                .when(entry.today, |day| day.font_weight(FontWeight::BOLD))
                .when(outside, |day| day.text_color(tokens::text_faint))
                .into_element()
        }
    }
}
