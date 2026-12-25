//! How fast models answer, the same wherever it is told: under an answer, of
//! the requests of its turn, and in the Usage tab, of all those of a period.
//!
//! A request's speed is the tokens it wrote, its thoughts among them, over the
//! time from when it was sent until its answer was whole: the wait for the first
//! token is a part of that, and so it is slower than the text seems to stream.
//! What the tools do between two requests is no part of any. Several requests are
//! told of by the average one: a long answer counts no more than a short call of
//! a tool. One whose agent did not tell its time is left out, and so is one that
//! wrote nothing.

use std::ops::AddAssign;

use serde::{Deserialize, Serialize};

/// What is known of the time some requests took.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Speed {
    /// Tokens a second.
    rates: Average,
    /// Milliseconds until the first token.
    firsts: Average,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
struct Average {
    sum: f64,
    count: u32,
}

impl Average {
    fn of(known: Option<f64>) -> Self {
        Self {
            sum: known.unwrap_or_default(),
            count: known.is_some().into(),
        }
    }

    fn get(self) -> Option<u32> {
        (self.count > 0).then(|| (self.sum / f64::from(self.count)) as u32)
    }
}

impl AddAssign for Average {
    fn add_assign(&mut self, more: Self) {
        self.sum += more.sum;
        self.count += more.count;
    }
}

impl Speed {
    /// Of one request that wrote `written` tokens in `took` milliseconds, and
    /// the first of them after `first`; each 0 where it is not known.
    pub(crate) fn of(written: u64, took: u32, first: u32) -> Self {
        let rate = (written > 0 && took > 0).then(|| written as f64 * 1e3 / f64::from(took));
        Self {
            rates: Average::of(rate),
            firsts: Average::of((first > 0).then(|| first.into())),
        }
    }

    /// The tokens a request wrote in a second.
    pub(crate) fn a_second(self) -> Option<u32> {
        self.rates.get()
    }

    /// How long a request took to its first token, in seconds: "0.7s".
    pub(crate) fn to_first(self) -> Option<String> {
        let first = self.firsts.get()?;
        Some(format!("{:.1}s", f64::from(first) / 1e3))
    }

    /// Of how many requests something is known.
    pub(crate) fn requests(self) -> u32 {
        self.rates.count.max(self.firsts.count)
    }
}

impl AddAssign for Speed {
    fn add_assign(&mut self, more: Self) {
        self.rates += more.rates;
        self.firsts += more.firsts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_told_of_by_the_average_one_and_only_those_that_tell() {
        // As OMP told them of a turn with two calls of tools.
        let mut turn = Speed::default();
        for (written, took, first) in [(68, 934, 887), (66, 709, 692), (220, 980, 647)] {
            turn += Speed::of(written, took, first);
        }
        assert_eq!(turn.a_second(), Some(130));
        assert_eq!(turn.to_first().as_deref(), Some("0.7s"));
        assert_eq!(turn.requests(), 3);

        // One that failed, and one of an agent that does not tell the first.
        turn += Speed::of(0, 20_000, 0);
        assert_eq!((turn.a_second(), turn.requests()), (Some(130), 3));
        let whole = Speed::of(281, 953, 0);
        assert_eq!((whole.a_second(), whole.to_first()), (Some(294), None));
        assert_eq!(Speed::default().a_second(), None);
    }
}
