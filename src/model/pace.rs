//! Whether a limit runs out before it starts over, at the present pace.
//!
//! The pace is what was used in the last stretch of a limit's window, a
//! seventh of it: a day of a week, so that the night counts too, and three
//! quarters of an hour of five hours. How much was used as the stretch began
//! is read from a line through what is known: nothing was, as the window
//! began, and then what the app was told since it runs. So right after a
//! start the pace is that of the window as a whole, and gets to be the
//! present one as more is seen. While no more is used it falls by itself.
//!
//! No pace is told of a window that is younger than a stretch, nor of one
//! that is not known to last a certain time.

use nsh_core::prelude::SharedString;

use crate::agent::{Millis, Usage, UsageWindow};

const MINUTE: Millis = 60_000;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;

/// How many stretches there are in a window.
const STRETCHES: Millis = 7;
/// Providers tell of whole percents, so that one more may be next to none.
const ROUNDING: f64 = 0.01;
/// What part of its window a limit has to run out early for it to be told:
/// less than that nobody can tell.
const LEAST_EARLY: Millis = 20;
/// How far apart, as a part of a window, two times it starts over may be
/// for it to be the same window: some providers count from the present.
const SAME_WINDOW: Millis = 100;

/// What was told of the limits since the app runs.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    limits: Vec<Seen>,
}

/// What was told of a limit since it last started over.
#[derive(Debug)]
struct Seen {
    provider: SharedString,
    label: SharedString,
    lasts: Millis,
    resets_at: Millis,
    /// How much of it was used, and when that was told. Of what was told
    /// again and again only the first time and the last are there.
    told: Vec<(Millis, f64)>,
}

impl Pace {
    /// `usage` was told at `now`.
    pub(super) fn told(&mut self, now: Millis, usage: &[Usage]) {
        let mut before = std::mem::take(&mut self.limits);
        for of in usage {
            for window in &of.windows {
                let Some((lasts, resets_at)) = lasts(&window.lasts).zip(window.resets_at) else {
                    continue;
                };
                // An account more has limits of the same names.
                let known = before.iter().position(|seen| {
                    seen.is(&of.provider, window)
                        && (seen.resets_at - resets_at).abs() <= lasts / SAME_WINDOW
                });
                let told = known.map(|at| before.swap_remove(at).told);
                let mut seen = Seen {
                    provider: of.provider.clone(),
                    label: window.label.clone(),
                    lasts,
                    resets_at,
                    told: told.unwrap_or_default(),
                };
                seen.add(now, f64::from(window.used));
                self.limits.push(seen);
            }
        }
    }

    /// How long before it starts over the limit runs out, roughly; none
    /// where it lasts.
    pub(super) fn early(
        &self,
        provider: &SharedString,
        window: &UsageWindow,
        now: Millis,
    ) -> Option<Millis> {
        let same =
            |seen: &&Seen| seen.is(provider, window) && window.resets_at == Some(seen.resets_at);
        self.limits.iter().find(same)?.early(now).map(roughly)
    }
}

impl Seen {
    fn is(&self, provider: &SharedString, window: &UsageWindow) -> bool {
        self.provider == *provider && self.label == window.label
    }

    fn stretch(&self) -> Millis {
        self.lasts / STRETCHES
    }

    fn add(&mut self, now: Millis, used: f64) {
        // It started over before its time.
        if self
            .told
            .last()
            .is_some_and(|(_, before)| before - used > 1.5 * ROUNDING)
        {
            self.told.clear();
        }
        match &mut self.told[..] {
            [.., (_, one), (at, other)] if *one == used && *other == used => *at = now,
            _ => self.told.push((now, used)),
        }
        // What is before the last one that a stretch can begin after.
        let from = now - self.stretch();
        let past = self.told.partition_point(|(at, _)| *at <= from);
        self.told.drain(..past.saturating_sub(1));
    }

    fn early(&self, now: Millis) -> Option<Millis> {
        let began = self.resets_at - self.lasts;
        let from = now - self.stretch();
        let (_, used) = *self.told.last()?;
        if from < began || now >= self.resets_at || used >= 1.0 {
            return None;
        }
        let more = used - self.used_at(began, from) - ROUNDING;
        if more <= 0.0 {
            return None;
        }
        let runs_out_in = (1.0 - used) / more * self.stretch() as f64;
        let early = self.resets_at - now - runs_out_in as Millis;
        (early >= self.lasts / LEAST_EARLY).then_some(early)
    }

    /// How much of it was used at `time`, in a window that `began` then.
    fn used_at(&self, began: Millis, time: Millis) -> f64 {
        let mut before = (began, 0.0);
        for &(at, used) in &self.told {
            if at > time {
                let part = (time - before.0) as f64 / (at - before.0) as f64;
                return before.1 + (used - before.1) * part;
            }
            before = (at, used);
        }
        before.1
    }
}

/// How long a window that is called `name` lasts: "5 hour", "weekly", "7
/// day". None where that does not tell.
fn lasts(name: &str) -> Option<Millis> {
    let words = name.split(|letter: char| !letter.is_ascii_alphanumeric());
    let mut count = 1;
    for word in words.filter(|word| !word.is_empty()) {
        let lasts = match word {
            "minute" | "minutes" => count * MINUTE,
            "hour" | "hours" => count * HOUR,
            "day" | "days" => count * DAY,
            "week" | "weeks" => count * 7 * DAY,
            "month" | "months" => count * 30 * DAY,
            "hourly" => HOUR,
            "daily" => DAY,
            "weekly" => 7 * DAY,
            "monthly" => 30 * DAY,
            _ => {
                count = word.parse::<u16>().map_or(1, Millis::from);
                continue;
            }
        };
        return Some(lasts).filter(|lasts| *lasts > 0);
    }
    None
}

/// `time` as it can be told of what is to come: to five minutes, to an hour,
/// and from a day on to a day.
fn roughly(time: Millis) -> Millis {
    let to = |unit: Millis| (time + unit / 2) / unit * unit;
    if time < HOUR {
        to(5 * MINUTE)
    } else if time < DAY {
        to(HOUR)
    } else {
        to(DAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window of five hours that begins at 0.
    const RESET: Millis = 5 * HOUR;

    fn limit(lasts: &'static str, used: f32, resets_at: Millis) -> Vec<Usage> {
        vec![Usage {
            provider: "Anthropic".into(),
            windows: vec![UsageWindow {
                label: lasts.into(),
                lasts: lasts.into(),
                models: Vec::new(),
                used,
                resets_at: Some(resets_at),
            }],
        }]
    }

    /// How early the limit that was told last runs out, at `now`.
    fn early(pace: &Pace, now: Millis) -> Option<Millis> {
        let seen = pace.limits.last().unwrap();
        seen.early(now).map(roughly)
    }

    /// Of five hours, told of at these minutes.
    fn five_hours(told: &[(Millis, f32)]) -> Pace {
        let mut pace = Pace::default();
        for &(at, used) in told {
            pace.told(at * MINUTE, &limit("5 hour", used, RESET));
        }
        pace
    }

    #[test]
    fn a_limit_told_once_goes_on_as_its_window_did_so_far() {
        // Half of it in two hours: the rest lasts two more, a little longer
        // for what may be rounded.
        let pace = five_hours(&[(120, 0.5)]);
        assert_eq!(early(&pace, 2 * HOUR), Some(55 * MINUTE));
        // At this one it lasts.
        assert_eq!(early(&five_hours(&[(120, 0.35)]), 2 * HOUR), None);
        // A quarter of an hour is the least that is told.
        assert_eq!(early(&five_hours(&[(120, 0.42)]), 2 * HOUR), None);
    }

    #[test]
    fn nothing_is_told_in_the_first_minutes_of_a_window() {
        let pace = five_hours(&[(5, 0.1), (30, 0.4)]);
        assert_eq!(early(&pace, 30 * MINUTE), None);
        assert_eq!(early(&pace, 42 * MINUTE), None);
        assert!(early(&pace, 43 * MINUTE).is_some());
        // Of a week that is the first day.
        let mut pace = Pace::default();
        pace.told(8 * HOUR, &limit("7 day", 0.2, 7 * DAY));
        assert_eq!(early(&pace, 8 * HOUR), None);
        assert_eq!(early(&pace, 23 * HOUR), None);
        assert_eq!(early(&pace, DAY), Some(2 * DAY));
        pace.told(DAY, &limit("7 day", 0.3, 7 * DAY));
        assert_eq!(early(&pace, DAY), Some(4 * DAY));
    }

    #[test]
    fn a_percent_more_is_no_pace() {
        // Nearly used up, and next to nothing is used of it now.
        let pace = five_hours(&[(60, 0.95), (120, 0.95), (165, 0.96)]);
        assert_eq!(early(&pace, 165 * MINUTE), None);
        let pace = five_hours(&[(60, 0.93), (120, 0.93), (165, 0.96)]);
        assert!(early(&pace, 165 * MINUTE).is_some());
        // Nor does a percent less begin it anew.
        let pace = five_hours(&[(60, 0.5), (110, 0.49), (120, 0.51)]);
        assert_eq!(early(&pace, 120 * MINUTE), None);
    }

    #[test]
    fn it_goes_away_as_the_pace_falls_or_nothing_is_used() {
        let mut pace = five_hours(&[(60, 0.1), (100, 0.4)]);
        assert!(early(&pace, 100 * MINUTE).is_some());
        // Less is used from here on.
        for (at, used) in [(110, 0.41), (120, 0.42), (130, 0.43), (140, 0.44)] {
            pace.told(at * MINUTE, &limit("5 hour", used, RESET));
        }
        assert_eq!(early(&pace, 140 * MINUTE), None);
        // Nothing is, and nothing is told either.
        let pace = five_hours(&[(60, 0.1), (100, 0.4)]);
        assert_eq!(early(&pace, 130 * MINUTE), None);
    }

    #[test]
    fn a_rise_is_told_though_the_window_as_a_whole_was_quiet() {
        let pace = five_hours(&[(60, 0.02), (150, 0.02), (190, 0.6)]);
        assert_eq!(early(&pace, 190 * MINUTE), Some(roughly(80 * MINUTE)));
    }

    #[test]
    fn a_window_that_started_over_has_no_past() {
        let mut pace = five_hours(&[(60, 0.1), (240, 0.9)]);
        assert!(early(&pace, 240 * MINUTE).is_some());
        // It is over, and the provider has not told of the next one.
        assert_eq!(early(&pace, RESET), None);
        let next = RESET + 5 * HOUR;
        pace.told(RESET + MINUTE, &limit("5 hour", 0.02, next));
        for after in [1, 30, 43, 60] {
            assert_eq!(early(&pace, RESET + after * MINUTE), None);
        }
        // One that starts over before its time is not told by what was used
        // before that.
        let mut pace = five_hours(&[(60, 0.1), (100, 0.4)]);
        pace.told(105 * MINUTE, &limit("5 hour", 0.0, RESET));
        pace.told(110 * MINUTE, &limit("5 hour", 0.05, RESET));
        assert_eq!(early(&pace, 110 * MINUTE), None);
    }

    #[test]
    fn a_reset_that_is_told_a_little_differently_is_the_same_one() {
        // Used up fast at first, and hardly any more since: only the window
        // as a whole would run out.
        let known = [(60, 0.5), (100, 0.5)];
        let mut pace = five_hours(&known);
        pace.told(120 * MINUTE, &limit("5 hour", 0.51, RESET + 1_500));
        assert_eq!(early(&pace, 120 * MINUTE), None);
        let mut pace = five_hours(&known);
        pace.told(120 * MINUTE, &limit("5 hour", 0.51, RESET + HOUR));
        assert_eq!(pace.limits[0].told.len(), 1, "that is another one");
    }

    #[test]
    fn what_is_told_again_and_again_takes_no_room() {
        let mut pace = Pace::default();
        for minute in 0..290 {
            let used = (minute / 60) as f32 * 0.1;
            pace.told(minute * MINUTE, &limit("5 hour", used, RESET));
        }
        assert!(pace.limits[0].told.len() <= 4, "{pace:?}");
    }

    #[test]
    fn a_window_lasts_what_it_is_called() {
        for (name, time) in [
            ("5 hour", Some(5 * HOUR)),
            ("5-hour window", Some(5 * HOUR)),
            ("claude 7 day (fable)", Some(7 * DAY)),
            ("weekly quota", Some(7 * DAY)),
            ("daily free", Some(DAY)),
            ("monthly", Some(30 * DAY)),
            ("gpt 5 weekly", Some(7 * DAY)),
            ("requests", None),
            ("0 hour", None),
        ] {
            assert_eq!(lasts(name), time, "{name}");
        }
    }
}
