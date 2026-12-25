//! Times and figures as the views write them.

use std::path::Path;

use chrono::{DateTime, Datelike, Local};
use nsh_core::prelude::SharedString;

use crate::agent::Millis;
use crate::remote::FROM_PHONES;

const SECOND: Millis = 1_000;
const MINUTE: Millis = 60 * SECOND;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;

/// How long something has gone on or took: "8s", "1m 04s", "2h 05m".
pub(crate) fn elapsed(time: Millis) -> SharedString {
    let time = time.max(0);
    if time < MINUTE {
        format!("{}s", time / SECOND)
    } else if time < HOUR {
        format!("{}m {:02}s", time / MINUTE, time % MINUTE / SECOND)
    } else {
        format!("{}h {:02}m", time / HOUR, time % HOUR / MINUTE)
    }
    .into()
}

/// How long ago something was, roughly: "now", "4m", "3h", "2d".
pub(crate) fn ago(time: Millis) -> SharedString {
    if time < MINUTE {
        "now".into()
    } else if time < HOUR {
        format!("{}m", time / MINUTE).into()
    } else if time < DAY {
        format!("{}h", time / HOUR).into()
    } else {
        format!("{}d", time / DAY).into()
    }
}

/// The hours and days of a time to come: "3h", "2d 5h", "4d"; the minutes of
/// one that has none.
pub(crate) fn ahead(time: Millis) -> SharedString {
    match time % DAY / HOUR {
        hours if time >= DAY && hours > 0 => format!("{}d {hours}h", time / DAY).into(),
        _ => ago(time),
    }
}

/// How long until something: "in 40m", "in 3h 20m", "in 4d 6h".
pub(crate) fn until(time: Millis) -> SharedString {
    if time < MINUTE {
        "in a moment".into()
    } else if time < HOUR {
        format!("in {}m", time / MINUTE).into()
    } else if time < DAY {
        format!("in {}h {:02}m", time / HOUR, time % HOUR / MINUTE).into()
    } else {
        format!("in {}", ahead(time)).into()
    }
}

/// How much of a time is left, roughly: "<1m left", "3h left", "4d left".
pub(crate) fn left(time: Millis) -> SharedString {
    if time < MINUTE {
        "<1m left".into()
    } else {
        format!("{} left", ago(time)).into()
    }
}

/// A time of the system's clock, in milliseconds, as the user's clock and
/// calendar have it: "22 Dec 2026, 14:32".
pub(crate) fn date(time: Millis) -> SharedString {
    written(local(time), "%-d %b %Y, %H:%M")
}

/// The same in short: the time of day alone where it is `now`'s day, and
/// the year only where it is another. "14:32", "22 Dec, 14:32".
pub(crate) fn moment(time: Millis, now: Millis) -> SharedString {
    let (time, now) = (local(time), local(now));
    let pattern = if time.map(|time| time.date_naive()) == now.map(|now| now.date_naive()) {
        "%H:%M"
    } else if time.map(|time| time.year()) == now.map(|now| now.year()) {
        "%-d %b, %H:%M"
    } else {
        "%-d %b %Y, %H:%M"
    };
    written(time, pattern)
}

fn local(time: Millis) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(time).map(|time| time.with_timezone(&Local))
}

fn written(time: Option<DateTime<Local>>, pattern: &str) -> SharedString {
    time.map(|time| time.format(pattern).to_string())
        .unwrap_or_default()
        .into()
}

/// From when to when something went on, as the user's clock has it, or since
/// when it does: "14:32 \u{2013} 14:35", "Since 14:32". Of another day than
/// `now` it has that too: "22 Dec, 14:32 \u{2013} 14:35".
pub(crate) fn span(from: Millis, to: Option<Millis>, now: Millis) -> SharedString {
    let local = |time| Some(DateTime::from_timestamp_millis(time)?.with_timezone(&Local));
    let (Some(from), Some(now)) = (local(from), local(now)) else {
        return SharedString::default();
    };
    let day = if from.date_naive() == now.date_naive() {
        "%H:%M"
    } else {
        "%-d %b, %H:%M"
    };
    match to.map(local) {
        Some(to) => {
            let time = |of: DateTime<Local>| of.format("%H:%M").to_string();
            let to = to.map(time).filter(|to| *to != time(from));
            let to = to.map(|to| format!(" \u{2013} {to}")).unwrap_or_default();
            format!("{}{to}", from.format(day))
        }
        None => format!("Since {}", from.format(day)),
    }
    .into()
}

/// How many there are of something, roughly: "840", "1.2k", "42k", "1.3M",
/// "2.2B".
pub(crate) fn count(number: u64) -> SharedString {
    let tenths = |unit: u64| (number + unit / 20) / (unit / 10);
    let short = |unit: u64, name: char| match tenths(unit) {
        tenths @ ..100 if tenths % 10 > 0 => format!("{}.{}{name}", tenths / 10, tenths % 10),
        _ => format!("{}{name}", (number + unit / 2) / unit),
    };
    match number {
        0..1_000 => number.to_string(),
        1_000..999_500 => short(1_000, 'k'),
        999_500..999_500_000 => short(1_000_000, 'M'),
        _ => short(1_000_000_000, 'B'),
    }
    .into()
}

/// How much data it is: "812 bytes", "34.2 KB", "1.5 MB".
pub(crate) fn bytes(count: u64) -> String {
    match count {
        0..1_000 => format!("{count} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", count as f64 / 1e3),
        _ => format!("{:.1} MB", count as f64 / 1e6),
    }
}

/// An amount of dollars, to the cent.
pub(crate) fn dollars(amount: f64) -> SharedString {
    if amount < 0.01 {
        "<$0.01".into()
    } else {
        format!("${amount:.2}").into()
    }
}

/// An amount as it was chosen, to its last figure: "$5.00", "$0.0025".
pub(crate) fn amount(amount: f64) -> String {
    let cents = format!("{amount:.2}");
    let whole = format!("{amount:.6}");
    let whole = whole.trim_end_matches('0');
    format!(
        "${}",
        if whole.len() > cents.len() {
            whole
        } else {
            &cents
        }
    )
}

/// Where something is, from the user's own folder on: `~/Work/harbor`.
pub(crate) fn path(path: &str) -> SharedString {
    let home = std::env::home_dir();
    match home.and_then(|home| Path::new(path).strip_prefix(home).ok()) {
        Some(rest) => Path::new("~").join(rest).display().to_string().into(),
        None => path.to_owned().into(),
    }
}

/// The name of the file at `path`: for one that a phone sent, without what the
/// computer put before the name it had there.
pub(crate) fn file_name(path: &str) -> SharedString {
    let at = Path::new(path);
    let name = at.file_name().and_then(|name| name.to_str());
    let name = name.unwrap_or(path);
    let is_sent = at.parent().is_some_and(|of| of.ends_with(FROM_PHONES));
    let own = is_sent.then(|| name.split_once('-')).flatten();
    own.map_or(name, |(_, own)| own).to_owned().into()
}

/// The first line of what is said, cut to `most` characters.
pub(crate) fn one_line(said: &str, most: usize) -> String {
    let line = said.trim().lines().next().unwrap_or_default().trim_end();
    let cut = line.char_indices().nth(most).map(|(at, _)| at);
    match cut {
        Some(at) => format!("{}\u{2026}", line[..at].trim_end()),
        None if line.len() < said.trim().len() => format!("{line}\u{2026}"),
        None => line.to_owned(),
    }
}

/// What a model or another device calls something, in one line: without what cannot
/// be seen or would turn the text around it.
pub(crate) fn visible(text: &str) -> String {
    let is_seen = |letter: &char| {
        !matches!(letter, '\u{ad}' | '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let spaced = |letter: char| if letter.is_control() { ' ' } else { letter };
    let seen: String = text.chars().filter(is_seen).map(spaced).collect();
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bytes in hexadecimal digits.
pub(crate) fn in_digits(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn a_file_from_a_phone_is_called_what_it_is_there() {
        assert_eq!(file_name("/data/from-phones/e689-my-cat.png"), "my-cat.png");
        assert_eq!(file_name("/home/me/my-cat.png"), "my-cat.png");
    }

    #[test]
    fn a_span_has_its_day_only_where_that_is_another() {
        let at = |day, hour, minute| {
            let time = Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0);
            time.unwrap().timestamp_millis()
        };
        let (from, to, now) = (at(22, 9, 5), at(22, 9, 40), at(23, 1, 0));
        assert_eq!(span(from, Some(to), to), "09:05 \u{2013} 09:40");
        assert_eq!(span(from, Some(to), now), "22 Dec, 09:05 \u{2013} 09:40");
        assert_eq!(span(from, Some(from + 40 * SECOND), to), "09:05");
        assert_eq!(span(from, None, to), "Since 09:05");
        assert_eq!(span(from, None, now), "Since 22 Dec, 09:05");
    }

    #[test]
    fn times_are_written_in_their_two_largest_units() {
        for (time, elapsed_text, ago_text, until_text) in [
            (0, "0s", "now", "in a moment"),
            (59_999, "59s", "now", "in a moment"),
            (64_000, "1m 04s", "1m", "in 1m"),
            (HOUR + 5 * MINUTE, "1h 05m", "1h", "in 1h 05m"),
            (2 * DAY + HOUR, "49h 00m", "2d", "in 2d 1h"),
            (5 * DAY, "120h 00m", "5d", "in 5d"),
        ] {
            assert_eq!(elapsed(time).as_str(), elapsed_text);
            assert_eq!(ago(time).as_str(), ago_text);
            assert_eq!(until(time).as_str(), until_text);
        }
        assert_eq!(elapsed(-5).as_str(), "0s");
    }

    #[test]
    fn a_moment_has_its_day_and_year_only_where_those_are_not_todays() {
        let at = |year, month, day, hour, minute| {
            let time = Local.with_ymd_and_hms(year, month, day, hour, minute, 0);
            time.unwrap().timestamp_millis()
        };
        let time = at(2026, 12, 31, 23, 59);
        for (now, says) in [
            (time, "23:59"),
            (at(2026, 12, 31, 0, 0), "23:59"),
            (at(2026, 12, 30, 23, 59), "31 Dec, 23:59"),
            (at(2027, 1, 1, 0, 0), "31 Dec 2026, 23:59"),
            // The same day of another year is another day.
            (at(2027, 12, 31, 23, 59), "31 Dec 2026, 23:59"),
        ] {
            assert_eq!(moment(time, now).as_str(), says);
        }
    }

    #[test]
    fn counts_are_short_and_round_up_into_the_next_unit() {
        for (number, says) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1k"),
            (1_249, "1.2k"),
            (9_949, "9.9k"),
            (9_960, "10k"),
            (41_700, "42k"),
            (999_499, "999k"),
            (999_500, "1M"),
            (1_260_000, "1.3M"),
            (999_500_000, "1B"),
            (2_186_000_000, "2.2B"),
        ] {
            assert_eq!(count(number).as_str(), says);
        }
        assert_eq!(dollars(0.0017).as_str(), "<$0.01");
        assert_eq!(dollars(0.084).as_str(), "$0.08");
    }
}
