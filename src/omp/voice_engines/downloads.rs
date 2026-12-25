//! Has OMP download an engine.
//!
//! `omp setup speech` downloads the engine its settings name and, away from
//! a terminal, asks nothing and saves nothing. The work is not done by that
//! process: OMP has a worker for speech, one for all of its processes, which
//! goes on after the one that asked is gone and is found again by the next.
//! So a download is ended by ending the worker.
//!
//! That no dictation is cut off by it, neither the app's nor one of an OMP
//! of the user's, the downloads have a worker of their own. OMP has one for
//! each device it is told to work on, so it is told one that nobody has it
//! work on: finding it is not there, it takes the processor, as it does by
//! itself.

use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::known::{self, Known};
use super::{LOCAL, PRECISION, own_precision};
use crate::omp::own;
use crate::omp::process::Programs;

/// The device, and what OMP calls the worker for it.
const DEVICE: (&str, &str) = ("PI_TINY_DEVICE", "webnn-npu");
const WORKER: &str = "stt:webnn-npu:auto";
/// What OMP reads settings from besides the user's.
const OVERLAYS: &str = "PI_CONFIG_FILES";
/// After the engine that listens it would download one that speaks. It is
/// given none that exists, and stops at that, saying this.
const NO_VOICE: &str = "none/none";
const STOPS_AT: &str = "for the speech role";
/// What OMP calls the engine that listens in what it prints of both.
const LISTENS: &str = "Speech-to-Text model";
/// Right after a download began there is no worker to end yet: how long
/// until that is tried again.
const BETWEEN: Duration = Duration::from_millis(250);

/// Downloads the engine and waits until it is there. One that fails or is
/// ended leaves nothing that is not whole.
pub(crate) fn download(omp: &dyn Programs, selector: &str) -> Result<(), String> {
    let settings = json!({
        "providers": own_precision(),
        "modelRoles": { "dictation": selector, "speech": NO_VOICE },
        "retry": { "fallbackChains": { "dictation": [], "speech": [] } },
    });
    let env = with(&own::settings("download.yml", &settings.to_string())?);
    let ran = omp.run(&["setup", "speech"], &env, "")?;
    // It has the engine in memory now, up to 800 MB for a quarter of an hour
    // and for nobody: what listens has another worker.
    let _ = end_worker(omp);
    if ran.succeeded || ran.complaint.contains(STOPS_AT) {
        return Ok(());
    }
    if let Some(known) = of(selector) {
        known.sweep(&known::cache());
    }
    Err(why(&ran.complaint))
}

/// Ends the download, which `goes_on` until it says otherwise.
pub(crate) fn end(omp: &dyn Programs, goes_on: &AtomicBool) {
    while goes_on.load(Ordering::Acquire) && !end_worker(omp) {
        std::thread::sleep(BETWEEN);
    }
}

/// How many percent of the engine are there, where that can be told.
pub(crate) fn percent(selector: &str) -> Option<u8> {
    of(selector).map(|known| known.percent(&known::cache()))
}

/// Whether OMP has the engine of this id, by what it says itself.
pub(super) fn is_there(omp: &dyn Programs, id: &str) -> bool {
    let settings = json!({
        "modelRoles": { "dictation": format!("{LOCAL}/{id}") },
        "retry": { "fallbackChains": { "dictation": [] } },
    });
    let ran = own::settings(&format!("ask-{id}.yml"), &settings.to_string())
        .and_then(|overlay| omp.run(&["setup", "speech", "--json"], &with(&overlay), ""));
    // It fails where the one that speaks is missing, and prints both.
    let told = ran.map(|ran| serde_json::from_str::<Value>(&ran.printed).unwrap_or_default());
    told.is_ok_and(|told| told[LISTENS]["ready"] == true)
}

fn of(selector: &str) -> Option<&'static Known> {
    let (provider, id) = selector.split_once('/')?;
    Known::of(id).filter(|_| provider == LOCAL)
}

fn end_worker(omp: &dyn Programs) -> bool {
    let ran = omp.run(&["ps", "kill", WORKER], &[], "");
    ran.is_ok_and(|ran| ran.succeeded)
}

/// The environment in which OMP reads the settings at `overlay` too, after
/// those the user has it read.
fn with(overlay: &str) -> Vec<(String, String)> {
    let users = env::var_os(OVERLAYS).unwrap_or_default();
    let users = env::split_paths(&users).filter(|path| !path.as_os_str().is_empty());
    let all = env::join_paths(users.chain([overlay.into()]));
    let all = all.map_or_else(
        |_| overlay.to_owned(),
        |all| all.to_string_lossy().into_owned(),
    );
    vec![
        (OVERLAYS.to_owned(), all),
        (DEVICE.0.to_owned(), DEVICE.1.to_owned()),
        (PRECISION.to_owned(), String::new()),
    ]
}

/// Why it failed, out of what OMP complained of: without its mark, the name
/// of the repository and the kinds of error, which are for a programmer.
fn why(complaint: &str) -> String {
    let said = super::last_words(complaint);
    let said = said.trim_start_matches(|letter: char| !letter.is_alphanumeric());
    let said = said.rsplit_once("): ").map_or(said, |(_, why)| why);
    let kind = |word: &&str| word.ends_with(':');
    let words = said.split_whitespace().skip_while(kind);
    let said = words.collect::<Vec<_>>().join(" ");
    let end = if said.ends_with(['.', '?', '!']) {
        ""
    } else {
        "."
    };
    format!("{said}{end}")
}

#[cfg(test)]
mod tests {
    use super::why;

    #[test]
    fn a_failed_download_says_why_and_not_from_where() {
        let said = "\n\u{2718} Failed to download speech model (onnx-community/whisper-base): \
                    TypeError: ECONNREFUSED: Unable to connect. Is the computer able to access the url?\n";
        assert_eq!(
            why(said),
            "Unable to connect. Is the computer able to access the url?"
        );
        assert_eq!(why("\u{2718} No space left"), "No space left.");
    }
}
