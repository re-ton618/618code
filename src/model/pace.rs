//! Whether a limit runs out before it starts over, at the present pace.
//!
//! The pace is what was used in the last stretch of a limit's window, a
//! seventh of it: a day of a week, so that the night counts too, and three
//! quarters of an hour of five hours. How much was used as the stretch began
//! is read from a line through what is known: nothing was, as the window
//! began, and then what the app was told since it runs. So right after a
//! start the pace is that of the window as a whole, and gets to be the
//! present one as more is seen.
//!
//! The stretch ends with what was told last, and not at the present: until
//! more is told nothing is known of what was used since. Only once it should
//! have been told, it is taken that nothing was, and the pace falls by
//! itself.
//!
//! No pace is told of a window that is younger than a stretch, nor of one
//! that is not known to last a certain time.

use std::time::Duration;

use nsh_core::prelude::SharedString;

use crate::agent::{Millis, Usage, UsageWindow};

const MINUTE: Millis = 60_000;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;

/// How often the limits are asked for while a thread runs that counts
/// against one: a turn may take hours, and nothing else tells of the pace.
pub(crate) const RENEWS: Duration = Duration::from_secs(5 * 60);
/// How long what was told is as good as the present.
const FRESH: Millis = 2 * RENEWS.as_millis() as Millis;
/// How many stretches there are in a window.
const STRETCHES: Millis = 7;
/// Providers tell of whole percents, so that one more may be next to none,
/// and a steady pace goes up and down by that. So a limit is told of once it
/// runs out early even if this much less was used, and until it lasts even
/// if this much more was: it does not come and go.
const ROUNDING: f64 = 0.01;
/// What part of its window a limit has to run out early for it to be told:
/// less than that nobody can tell.
const LEAST_EARLY: Millis = 20;
/// How far apart, as a part of a window, two times it starts over may be
/// for it to be the same window: some providers count from the present.
const SAME_WINDOW: Millis = 100;

/// From how many days on the hours are not told of how early a limit runs
/// out.
const FEW_DAYS: Millis = 3 * DAY;

/// How much earlier than it starts over a limit runs out, as it can be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Early {
    /// This much, roughly.
    By(Millis),
    /// It runs out so soon that this is as good as all the time that is left.
    WithinTheHour,
}

impl Early {
    /// `early` as it is told beside the time that is `left` until it starts
    /// over. Both are cut to what is told of them, never rounded, and told by
    /// the hour where they would be the same in days.
    fn told(early: Millis, left: Millis) -> Self {
        let units: &[Millis] = match early {
            FEW_DAYS.. => &[DAY, HOUR],
            HOUR.. => &[HOUR],
            _ => &[5 * MINUTE, MINUTE],
        };
        let cut = |unit: &Millis| (early / unit * unit, left / unit * unit);
        let mut told = units.iter().map(cut);
        told.find(|(early, left)| *early > 0 && early < left)
            .map_or(Self::WithinTheHour, |(early, _)| Self::By(early))
    }
}

/// Where a limit is in what was told: which provider's, and which of those.
pub(crate) type Place = (usize, usize);

/// All limits in `usage`, and where each is.
pub(super) fn places(usage: &[Usage]) -> impl Iterator<Item = (Place, &Usage, &UsageWindow)> {
    usage.iter().enumerate().flat_map(|(which, of)| {
        let windows = of.windows.iter().enumerate();
        windows.map(move |(at, window)| ((which, at), of, window))
    })
}

/// What was told of the limits since the app runs.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    limits: Vec<Seen>,
}

/// What was told of a limit since it last started over.
#[derive(Debug, Clone)]
struct Seen {
    place: Place,
    provider: SharedString,
    label: SharedString,
    lasts: Millis,
    resets_at: Millis,
    /// How much of it was used, and when that was told. Of what was told
    /// again and again only the first time and the last are there.
    told: Vec<(Millis, f64)>,
    /// It was to be told that it runs out early, as of the last time.
    early: bool,
}

impl Pace {
    /// `usage` was told at `now`.
    pub(super) fn told(&mut self, now: Millis, usage: &[Usage]) {
        let limits = places(usage).filter_map(|(place, of, window)| {
            Some(Seen {
                place,
                provider: of.provider.clone(),
                label: window.label.clone(),
                lasts: window
                    .length
                    .filter(|length| *length > 0)
                    .or_else(|| lasts(&window.lasts))?,
                resets_at: window.resets_at?,
                told: vec![(now, f64::from(window.used))],
                early: false,
            })
        });
        let before = std::mem::replace(&mut self.limits, limits.collect());
        // Those of several accounts may be all the same but for how much is
        // used. They are told in one order; where one is missing, or new,
        // nobody knows which is which.
        let alike = |limits: &[Seen], as_this: &Seen| {
            let places = 0..limits.len();
            places
                .filter(|at| limits[*at].is_window_of(as_this))
                .collect::<Vec<_>>()
        };
        for at in 0..self.limits.len() {
            let ours = alike(&self.limits, &self.limits[at]);
            let theirs = alike(&before, &self.limits[at]);
            if ours.len() == theirs.len()
                && let Some(which) = ours.iter().position(|of| *of == at)
            {
                self.limits[at].go_on_from(&before[theirs[which]]);
            }
            let early = self.limits[at].early(now).is_some();
            self.limits[at].early = early;
        }
    }

    /// How long before it starts over the limit at `place` runs out; none
    /// where it lasts.
    pub(super) fn early(&self, place: Place, now: Millis) -> Option<Early> {
        let seen = self.limits.iter().find(|seen| seen.place == place)?;
        seen.told_early(now)
    }

    /// The system's clock was set `by` this much later ([`super::clock`]).
    pub(super) fn clock_set(&mut self, by: Millis) {
        for seen in &mut self.limits {
            seen.resets_at -= by;
        }
    }
}

impl Seen {
    fn is_window_of(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.label == other.label
            && self.lasts == other.lasts
            && (self.resets_at - other.resets_at).abs() <= self.lasts / SAME_WINDOW
    }

    fn stretch(&self) -> Millis {
        self.lasts / STRETCHES
    }

    /// Takes what was told of it `before` the one time it has itself.
    fn go_on_from(&mut self, before: &Self) {
        let (now, used) = self.told[0];
        // Else it started over before its time.
        if before
            .told
            .last()
            .is_none_or(|(_, last)| last - used > 1.5 * ROUNDING)
        {
            return;
        }
        self.early = before.early;
        self.told.clone_from(&before.told);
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
        let (at, used) = *self.told.last()?;
        // What the stretch ends with, and what is to come begins.
        let to = at.max(now - FRESH);
        let from = to - self.stretch();
        if from < began || now >= self.resets_at || used >= 1.0 {
            return None;
        }
        let more = used - self.used_at(began, from);
        if more <= ROUNDING {
            return None;
        }
        let early = |more: f64| {
            let runs_out_in = (1.0 - used) / more * self.stretch() as f64;
            self.resets_at - to - runs_out_in as Millis
        };
        let sure = if self.early { ROUNDING } else { -ROUNDING };
        let least = self.lasts / LEAST_EARLY;
        (early(more + sure) >= least).then(|| early(more).max(least))
    }

    fn told_early(&self, now: Millis) -> Option<Early> {
        let early = self.early(now)?;
        Some(Early::told(early, self.resets_at - now))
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

#[cfg(test)]
mod tests {
    use super::Early::{By, WithinTheHour};
    use super::*;
    use crate::format;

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
                length: None,
            }],
        }]
    }

    /// How early the limit that was told last runs out, at `now`.
    fn early(pace: &Pace, now: Millis) -> Option<Early> {
        pace.limits.last().unwrap().told_early(now)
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
        // Half of it in two hours: the rest lasts two more.
        let pace = five_hours(&[(120, 0.5)]);
        assert_eq!(early(&pace, 2 * HOUR), Some(By(HOUR)));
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
        let pace = five_hours(&[(5, 0.1), (30, 0.4), (45, 0.5)]);
        assert!(early(&pace, 45 * MINUTE).is_some());
        // Of a week that is the first day.
        let mut pace = Pace::default();
        pace.told(8 * HOUR, &limit("7 day", 0.2, 7 * DAY));
        assert_eq!(early(&pace, 8 * HOUR), None);
        pace.told(DAY, &limit("7 day", 0.3, 7 * DAY));
        assert_eq!(early(&pace, DAY), Some(By(3 * DAY)));
    }

    /// How early a limit of five hours that is used at this pace, in percents
    /// an hour, was told to run out, each minute that it could be: it is
    /// told every five minutes, in whole percents.
    fn minutes(pace: f64) -> Vec<Option<Early>> {
        let mut seen = Pace::default();
        let mut says = Vec::new();
        for minute in 0..200 {
            if minute % 5 == 0 {
                let used = (pace * minute as f64 / 60.0).round() / 100.0;
                seen.told(minute * MINUTE, &limit("5 hour", used as f32, RESET));
            }
            if minute >= 45 {
                says.push(early(&seen, minute * MINUTE));
            }
        }
        says
    }

    #[test]
    fn at_a_steady_pace_what_is_told_stands_still() {
        for pace in [21.5, 22.0, 22.5, 23.0, 25.0, 30.0] {
            let says = minutes(pace);
            // Between two readings nothing is news, but that it is soon.
            for five in says.chunks(5) {
                let still = |says: &Option<Early>| [five[0], Some(WithinTheHour)].contains(says);
                assert!(five.iter().all(still), "{pace}: {says:?}");
            }
            // Once told, it is told on.
            let first = says.iter().position(Option::is_some).unwrap();
            assert!(
                says[first..].iter().all(Option::is_some),
                "{pace}: {says:?}"
            );
        }
        // It lasts, or as good as that.
        for pace in [15.0, 20.0, 20.5] {
            let says = minutes(pace);
            assert!(says.iter().all(Option::is_none), "{pace}: {says:?}");
        }
    }

    #[test]
    fn what_should_have_been_told_anew_falls_by_itself() {
        let pace = five_hours(&[(60, 0.1), (100, 0.4)]);
        let exactly = |at| pace.limits[0].early(at * MINUTE);
        assert!(exactly(100).is_some());
        assert_eq!(exactly(110), exactly(100));
        assert!(exactly(120) < exactly(100));
        assert_eq!(early(&pace, 145 * MINUTE), None);
    }

    #[test]
    fn limits_of_the_same_name_and_reset_have_a_pace_each() {
        let of = |used: &[f32]| {
            let mut usage = limit("7 day", 0.0, 7 * DAY);
            let window = usage[0].windows[0].clone();
            let windows = used.iter().map(|used| UsageWindow {
                used: *used,
                ..window.clone()
            });
            usage[0].windows = windows.collect();
            usage
        };
        let mut pace = Pace::default();
        let told = |pace: &Pace, day| [0, 1].map(|at| pace.early((0, at), day * DAY).is_some());
        // The first was used before that, and the other since.
        pace.told(DAY, &of(&[0.5, 0.02]));
        pace.told(2 * DAY, &of(&[0.51, 0.3]));
        assert_eq!(told(&pace, 2), [false, true]);
        // One is missing for once: neither goes on from the other.
        pace.told(3 * DAY, &of(&[0.31]));
        pace.told(3 * DAY + HOUR, &of(&[0.52, 0.31]));
        let line = |at: usize| pace.limits[at].told.len();
        assert_eq!((line(0), line(1)), (1, 1));
    }

    #[test]
    fn a_window_is_as_long_as_is_told_whatever_it_is_called() {
        let mut usage = limit("5h", 0.5, RESET);
        let mut pace = Pace::default();
        pace.told(2 * HOUR, &usage);
        assert!(pace.limits.is_empty(), "the name does not tell");
        usage[0].windows[0].length = Some(5 * HOUR);
        pace.told(2 * HOUR, &usage);
        assert_eq!(pace.early((0, 0), 2 * HOUR), Some(By(HOUR)));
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
        // Nothing is.
        let pace = five_hours(&[(60, 0.1), (100, 0.4), (105, 0.4), (143, 0.4)]);
        assert_eq!(early(&pace, 143 * MINUTE), None);
    }

    #[test]
    fn a_rise_is_told_though_the_window_as_a_whole_was_quiet() {
        let pace = five_hours(&[(60, 0.02), (150, 0.02), (190, 0.6)]);
        assert_eq!(early(&pace, 190 * MINUTE), Some(WithinTheHour));
    }

    #[test]
    fn it_never_runs_out_as_long_before_the_reset_as_that_is_away() {
        let week = 7 * DAY;
        let left = 93 * HOUR + 36 * MINUTE;
        let mut pace = Pace::default();
        pace.told(week - left, &limit("7 day", 0.93, week));
        // Both are three days.
        assert_eq!(early(&pace, week - left), Some(By(3 * DAY + 16 * HOUR)));
        assert_eq!(format::until(left), "in 3d 21h");

        for left in (4 * MINUTE..8 * DAY).step_by(13 * MINUTE as usize) {
            for early in (3 * MINUTE..left).step_by(17 * MINUTE as usize) {
                match Early::told(early, left) {
                    By(told) => {
                        assert!(told > 0 && told <= early);
                        let says = format!("in {}", format::ahead(told));
                        assert_ne!(format::until(left).as_str(), says, "{early} of {left}");
                    }
                    WithinTheHour => assert!(left - early < HOUR, "{early} of {left}"),
                }
            }
        }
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
