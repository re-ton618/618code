//! The times a thread can be snoozed until, and how they are written. All
//! are the system's, in milliseconds, and are shown as the user's clock and
//! calendar have them.

use chrono::offset::LocalResult;
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeDelta, TimeZone, Weekday};
use nsh_core::prelude::SharedString;

use crate::agent::Millis;

const HOUR: Millis = 60 * 60_000;
/// When a day begins.
const MORNING: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

/// The user's clock at `time`.
pub(crate) fn local(time: Millis) -> DateTime<Local> {
    let time = DateTime::from_timestamp_millis(time).unwrap_or_default();
    time.with_timezone(&Local)
}

/// The day after the one it is at `clock`, and when that begins: what a time
/// is picked from.
pub(crate) fn first_pick(clock: Millis) -> (NaiveDate, NaiveTime) {
    (local(clock).date_naive() + Days::new(1), MORNING)
}

/// When the user's clock says `time` on `day`. An hour that it skips is over
/// as it goes on; of one that comes twice it is the first.
pub(crate) fn at(day: NaiveDate, time: NaiveTime) -> Option<Millis> {
    let said = day.and_time(time);
    let mut tries = [said, said + TimeDelta::hours(1)].into_iter();
    let time = tries.find_map(|said| first(Local.from_local_datetime(&said)))?;
    Some(time.timestamp_millis())
}

/// The first of the times a clock says something at: they come in either
/// order.
fn first<Tz: TimeZone>(times: LocalResult<DateTime<Tz>>) -> Option<DateTime<Tz>> {
    match times {
        LocalResult::None => None,
        LocalResult::Single(only) => Some(only),
        LocalResult::Ambiguous(one, other) => Some(one.min(other)),
    }
}

/// The times that are offered, each with its name: "An hour · 15:20".
pub(crate) fn ready(clock: Millis) -> Vec<(String, Millis)> {
    let today = local(clock).date_naive();
    let tomorrow = today + Days::new(1);
    let monday = today.week(Weekday::Mon).first_day() + Days::new(7);
    let hours = |count: Millis| Some(clock + count * HOUR);
    let mut times = vec![
        ("An hour \u{b7} %H:%M", hours(1)),
        ("3 hours \u{b7} %H:%M", hours(3)),
        ("Tomorrow \u{b7} %H:%M", at(tomorrow, MORNING)),
    ];
    if monday != tomorrow {
        times.push(("Monday \u{b7} %-d %b, %H:%M", at(monday, MORNING)));
    }
    let named = |(name, time): (&str, Option<Millis>)| {
        let time = time?;
        Some((local(time).format(name).to_string(), time))
    };
    times.into_iter().filter_map(named).collect()
}

/// `time` as one says it at `clock`: "15:20", "tomorrow, 09:00", "Mon 28
/// Dec, 09:00", and with its year where that is another.
pub(crate) fn said(time: Millis, clock: Millis) -> SharedString {
    let (time, clock) = (local(time), local(clock));
    let (day, today) = (time.date_naive(), clock.date_naive());
    let format = if day == today {
        "%H:%M"
    } else if day == today + Days::new(1) {
        "tomorrow, %H:%M"
    } else if day.year() == today.year() {
        "%a %-d %b, %H:%M"
    } else {
        "%-d %b %Y, %H:%M"
    };
    time.format(format).to_string().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(day: u32, hour: u32, minute: u32) -> Millis {
        let day = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        at(day, NaiveTime::from_hms_opt(hour, minute, 0).unwrap()).unwrap()
    }

    #[test]
    fn the_times_offered_are_later_and_none_is_there_twice() {
        // The 24th is a Thursday, the 27th a Sunday, the 28th a Monday.
        let names = |clock| -> Vec<String> {
            let ready = ready(clock);
            assert!(ready.iter().all(|&(_, time)| time > clock));
            ready.into_iter().map(|(name, _)| name).collect()
        };
        let thursday = [
            "An hour \u{b7} 15:20",
            "3 hours \u{b7} 17:20",
            "Tomorrow \u{b7} 09:00",
            "Monday \u{b7} 28 Dec, 09:00",
        ];
        assert_eq!(names(on(24, 14, 20)), thursday);
        assert_eq!(names(on(27, 23, 30)).len(), 3);
        // On a Monday it is the next one.
        let monday = names(on(28, 8, 0)).pop().unwrap();
        assert_eq!(monday, "Monday \u{b7} 4 Jan, 09:00");
    }

    #[test]
    fn of_an_hour_that_comes_twice_it_is_the_first() {
        let at = |offset: i32| {
            let zone = chrono::FixedOffset::west_opt(offset * 3_600).unwrap();
            zone.with_ymd_and_hms(2027, 11, 7, 1, 30, 0).unwrap()
        };
        // New York, as its clocks go back.
        let (summer, winter) = (at(4), at(5));
        for times in [(summer, winter), (winter, summer)] {
            let times = LocalResult::Ambiguous(times.0, times.1);
            assert_eq!(first(times), Some(summer));
        }
    }

    #[test]
    fn a_time_is_told_as_far_as_it_is_away() {
        let clock = on(24, 14, 20);
        for (time, says) in [
            (on(24, 15, 0), "15:00"),
            (on(25, 0, 30), "tomorrow, 00:30"),
            (on(28, 9, 0), "Mon 28 Dec, 09:00"),
            (on(28, 9, 0) + 7 * 24 * HOUR, "4 Jan 2027, 09:00"),
        ] {
            assert_eq!(said(time, clock).as_str(), says);
        }
    }
}
