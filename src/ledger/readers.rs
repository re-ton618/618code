//! The agents whose files are read. Each is a [`Reader`]: where its files
//! are, and what a line of one adds to its [`Page`]. To add another agent,
//! give it a name in [`Agent`] and a reader in [`READERS`]; the rest of the
//! ledger does not know them apart.

mod claude_code;
mod entries;
mod omp;
mod pi;

use std::path::{Path, PathBuf};

use super::pages::{self, Call, Cost, Page, Tokens, Total};
use super::work;
use super::{Agent, Names};

pub(super) const READERS: [&dyn Reader; 3] = [&omp::Omp, &pi::Pi, &claude_code::ClaudeCode];
/// The one for what the app notes of the titles that OMP wrote for others.
pub(super) const OF_TITLES: &dyn Reader = &omp::Omp;

pub(super) trait Reader {
    fn agent(&self) -> Agent;

    /// Where it keeps its conversations, in the user's folder. In it are
    /// folders of files, one a conversation, and what belongs to one is in a
    /// folder beside it that is called like it.
    fn folder(&self, home: &Path) -> PathBuf;

    /// Whether the beginning of the line tells that it says nothing of what
    /// was used: most of a file is what tools printed, and long.
    fn passes_over(&self, line: &[u8]) -> bool;

    /// The first line is written again in its place as the conversation goes
    /// on.
    fn rewrites_first_line(&self) -> bool {
        false
    }

    /// Takes in what the line says. One that is no use, or cannot be read,
    /// changes nothing.
    fn read(&self, line: &[u8], page: &mut Page, names: &mut Names);
}

/// The type of the entry, where the line begins with it.
fn kind(line: &[u8]) -> Option<&[u8]> {
    word_after(line, b"{\"type\":\"")
}

/// The word after `start`, which the line begins with, up to its quote.
fn word_after<'a>(line: &'a [u8], start: &[u8]) -> Option<&'a [u8]> {
    let rest = line.strip_prefix(start)?;
    let end = rest.iter().position(|&byte| byte == b'"')?;
    Some(&rest[..end])
}

/// A time as the files write it, in milliseconds of the system's clock.
fn time(written: &str) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(written).ok()?;
    Some(time.timestamp_millis())
}
