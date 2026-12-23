//! Times and figures as the views write them.

use std::path::Path;

use nsh_core::prelude::SharedString;

use crate::agent::Millis;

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

/// How long until something: "in 40m", "in 3h 20m", "in 4d".
pub(crate) fn until(time: Millis) -> SharedString {
    if time < MINUTE {
        "in a moment".into()
    } else if time < HOUR {
        format!("in {}m", time / MINUTE).into()
    } else if time < DAY {
        format!("in {}h {:02}m", time / HOUR, time % HOUR / MINUTE).into()
    } else {
        format!("in {}d", time / DAY).into()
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

/// Where something is, from the user's own folder on: `~/Work/harbor`.
pub(crate) fn path(path: &str) -> SharedString {
    let home = std::env::home_dir();
    match home.and_then(|home| Path::new(path).strip_prefix(home).ok()) {
        Some(rest) => Path::new("~").join(rest).display().to_string().into(),
        None => path.to_owned().into(),
    }
}

/// The name of the file at `path`.
pub(crate) fn file_name(path: &str) -> SharedString {
    let name = Path::new(path).file_name().and_then(|name| name.to_str());
    name.unwrap_or(path).to_owned().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_in_their_two_largest_units() {
        for (time, elapsed_text, ago_text, until_text) in [
            (0, "0s", "now", "in a moment"),
            (59_999, "59s", "now", "in a moment"),
            (64_000, "1m 04s", "1m", "in 1m"),
            (HOUR + 5 * MINUTE, "1h 05m", "1h", "in 1h 05m"),
            (2 * DAY + HOUR, "49h 00m", "2d", "in 2d"),
        ] {
            assert_eq!(elapsed(time).as_str(), elapsed_text);
            assert_eq!(ago(time).as_str(), ago_text);
            assert_eq!(until(time).as_str(), until_text);
        }
        assert_eq!(elapsed(-5).as_str(), "0s");
    }
}
