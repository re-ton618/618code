//! What the agents on this computer used: tokens, and what those would cost
//! at the models' prices. It is read from the files the agents keep of their
//! conversations, whether this app ran them or not, and told as a [`Report`]
//! of a period. Nothing is written to those files, and nothing leaves the
//! computer.
//!
//! - [`readers`]: where each agent keeps its files, and what a line of one
//!   says. Another agent is one more of them;
//! - [`pages`]: a file as far as it was read, which goes on from there;
//! - [`prices`]: what the models cost, by the agents' own lists;
//! - [`work`]: which kind of work a call of a tool is;
//! - [`report`]: all of it added up.
//!
//! # Nothing is counted twice
//!
//! A conversation that was forked, resumed in another file or taken over by
//! another agent has its past in both. So each [`pages::Call`] of a model has a key
//! which its copies share, and only the first of them counts
//! ([`report::Report`]). What a file no longer has still counts: it was
//! used.
//!
//! # Reading
//!
//! Only what was added to a file since the last time is read, and all of it
//! again where it was written anew. What was read is kept in a file of the
//! app's own, so that a new run goes on from there. The first read is of a
//! gigabyte and more: as the app closes it ends at the line it is at
//! ([`Closing`]), and the next run goes on with it.

mod pages;
mod prices;
mod readers;
mod report;
#[cfg(test)]
mod tests;
mod work;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use pages::Page;
use prices::Prices;
use readers::{OF_TITLES, READERS, Reader};
pub(crate) use report::{Bar, Entry, Period, Report, Sum};

use crate::omp::titles;

/// What is kept is read again from the agents' files where it is of another
/// version: change it with what a reader takes in. Of files that are gone,
/// what another version read stays.
const VERSION: u32 = 1;
const KEPT_IN: &str = "usage.json";
/// What it is written as at first ends with this, and is left over where the
/// app was cut off. Another run of the app may be at it for this long.
const HALF: &str = "tmp";
const WRITES_FOR: Duration = Duration::from_secs(60);
/// What was read is kept once it is this much more: less is as soon read
/// again as written, as long as it is there.
const WORTH_KEEPING: u64 = 4 * 1024 * 1024;

/// An agent whose files are read.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub(crate) enum Agent {
    #[default]
    Omp,
    Pi,
    ClaudeCode,
}

impl Agent {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Omp => "OMP",
            Self::Pi => "Pi",
            Self::ClaudeCode => "Claude Code",
        }
    }
}

/// Where the ledger looks, and where it keeps what it read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Places {
    /// The user's folder, which the agents keep theirs in; none to read
    /// nothing.
    pub(crate) home: Option<PathBuf>,
    /// The app's own folder; none to keep nothing.
    pub(crate) data: Option<PathBuf>,
}

/// Whether the app closes. It is said while another thread reads, and never
/// taken back.
#[derive(Debug, Clone, Default)]
pub(crate) struct Closing(Arc<AtomicBool>);

impl Closing {
    pub(crate) fn begin(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn has_begun(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The names that calls have by number: each is said thousands of times.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Names {
    /// The provider and the id of each model.
    models: Vec<(String, String)>,
    tools: Vec<String>,
}

impl Names {
    fn model(&mut self, provider: &str, id: &str) -> u16 {
        let known = |(p, i): &(String, String)| p == provider && i == id;
        number(&mut self.models, known, || (provider.into(), id.into()))
    }

    fn tool(&mut self, name: &str) -> u16 {
        number(&mut self.tools, |known| known == name, || name.into())
    }
}

/// The place of the one that `is` finds, or of a new one at the end.
fn number<T>(names: &mut Vec<T>, is: impl Fn(&T) -> bool, new: impl FnOnce() -> T) -> u16 {
    let at = names.iter().position(is).unwrap_or_else(|| {
        names.push(new());
        names.len() - 1
    });
    // There are some dozens.
    u16::try_from(at).unwrap_or(u16::MAX)
}

/// What is kept between runs.
#[derive(Deserialize)]
struct Kept {
    version: u32,
    names: Names,
    pages: Vec<Page>,
    prices: Prices,
}

/// The same, to be written.
#[derive(Serialize)]
struct Keeps<'a> {
    version: u32,
    names: &'a Names,
    pages: Vec<&'a Page>,
    prices: &'a Prices,
}

pub(crate) struct Ledger {
    places: Places,
    names: Names,
    /// By the agent and the file's path in its folder.
    pages: BTreeMap<(Agent, String), Page>,
    prices: Prices,
    /// It has what was kept.
    opened: bool,
    /// Nothing is kept yet, or only what another version read.
    behind: bool,
    /// How much was read since it was last kept.
    unkept: u64,
    closing: Closing,
}

impl Ledger {
    pub(crate) fn new(places: Places) -> Self {
        Self {
            places,
            names: Names::default(),
            pages: BTreeMap::new(),
            prices: Prices::default(),
            opened: false,
            behind: true,
            unkept: 0,
            closing: Closing::default(),
        }
    }

    /// What ends a read that goes on, for [`Self::close`] to keep it.
    pub(crate) fn closing(&self) -> Closing {
        self.closing.clone()
    }

    /// Reads what is new in the agents' files. It waits for the disk, the
    /// first time for a second or more. Whether it came to the end: not
    /// where the app closes.
    pub(crate) fn read(&mut self) -> bool {
        if !std::mem::replace(&mut self.opened, true) {
            self.open();
        }
        let Some(home) = self.places.home.clone() else {
            return true;
        };
        for page in self.pages.values_mut() {
            page.gone = true;
        }
        for reader in READERS {
            self.read_in(reader, &reader.folder(&home));
        }
        // What titles of others' conversations cost. The app notes it only to be
        // read here.
        let costs = self
            .places
            .data
            .as_ref()
            .map(|data| data.join(titles::COSTS));
        let costs = costs.map_or_else(Vec::new, |folder| self.read_in(OF_TITLES, &folder));
        if self.closing.has_begun() {
            return false;
        }
        self.prices.read_pi(&home);
        let mut pages = self.pages.values();
        let lost = pages.any(|page| page.gone && page.unkept);
        let is_worth_it = self.unkept >= WORTH_KEEPING || lost;
        if is_worth_it || !costs.is_empty() || (self.behind && self.unkept > 0) {
            let is_kept = self.keep();
            for note in costs.iter().filter(|_| is_kept) {
                let _ = fs::remove_file(note);
            }
        }
        true
    }

    /// Reads what is new in this folder, and tells which files are read whole.
    fn read_in(&mut self, reader: &dyn Reader, folder: &Path) -> Vec<PathBuf> {
        let mut whole = Vec::new();
        for file in pages::find(folder, &self.closing) {
            if self.closing.has_begun() {
                break;
            }
            let place = (reader.agent(), file.path.clone());
            let page = self.pages.entry(place).or_default();
            page.gone = false;
            self.unkept += page.read_on(folder, &file, reader, &mut self.names, &self.closing);
            if page.has(&file) {
                whole.push(folder.join(&file.path));
            }
        }
        whole
    }

    /// The app closes: what was read may be gone the next time.
    pub(crate) fn close(&mut self) {
        if self.unkept > 0 {
            self.keep();
        }
    }

    /// Takes the prices from what OMP prints of its models.
    pub(crate) fn told_prices(&mut self, printed: &str) {
        if self.prices.read_omp(printed) {
            self.keep();
        }
    }

    /// All that was used, for each period, as of `now` in milliseconds of
    /// the system's clock.
    pub(crate) fn reports(&self, now: i64) -> Vec<Report> {
        report::reports(&self.pages, &self.names, &self.prices, now)
    }

    fn kept_in(&self) -> Option<PathBuf> {
        Some(self.places.data.as_ref()?.join(KEPT_IN))
    }

    fn open(&mut self) {
        let Some(bytes) = self.kept_in().and_then(|at| fs::read(at).ok()) else {
            return;
        };
        match serde_json::from_slice::<Kept>(&bytes) {
            Ok(kept) => {
                self.behind = kept.version != VERSION;
                self.names = kept.names;
                self.prices = kept.prices;
                for mut page in kept.pages {
                    page.old |= self.behind;
                    self.pages.insert(page.place(), page);
                }
            }
            Err(error) => log::warn!("618code: the usage is read anew: {error}"),
        }
    }

    /// Whether it could be kept.
    fn keep(&mut self) -> bool {
        let Some(at) = self.kept_in() else {
            return false;
        };
        self.unkept = 0;
        let keeps = Keeps {
            version: VERSION,
            names: &self.names,
            pages: self.pages.values().collect(),
            prices: &self.prices,
        };
        if let Err(error) = write(&at, &keeps) {
            log::warn!("618code: what was read of the usage is not kept: {error}");
            return false;
        }
        self.behind = false;
        for page in self.pages.values_mut() {
            page.unkept = false;
        }
        true
    }
}

/// Writes it beside its place first: another run of the app may read it.
fn write(at: &Path, keeps: &Keeps) -> std::io::Result<()> {
    if let Some(folder) = at.parent() {
        fs::create_dir_all(folder)?;
        clear(folder);
    }
    let beside = at.with_extension(format!("{}.{HALF}", std::process::id()));
    fs::write(&beside, serde_json::to_vec(keeps)?)?;
    fs::rename(beside, at)
}

/// Takes away what was left over by writes that were cut off.
fn clear(folder: &Path) {
    let name = Path::new(KEPT_IN).file_stem();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        // `usage.1234.tmp`
        let is_half = path.extension().is_some_and(|is| is == HALF)
            && path.file_stem().map(Path::new).and_then(Path::file_stem) == name;
        let since = entry.metadata().and_then(|about| about.modified()).ok();
        let since = since.and_then(|at| at.elapsed().ok());
        if is_half && since.is_some_and(|since| since > WRITES_FOR) {
            let _ = fs::remove_file(path);
        }
    }
}
