//! The engines OMP turns speech into text with, how it is given a key for
//! those of a provider, and how a process of it is started that listens
//! ([`launch`]). Their downloads are in [`downloads`].
//!
//! OMP is told of the app's choice by files of the app's own, which it
//! reads over the user's settings for that one process: those are never
//! written to. A server of the user's own is a provider OMP does not know,
//! so an extension tells it of that.

pub(crate) mod downloads;
mod known;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, io};

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use self::known::Known;
use super::offers::written;
use super::process::{Installed, PROGRAM, Programs, last_words};
use crate::model::settings::{ANY_LANGUAGE, Server, Voice};
use crate::model::voice::engines::{
    Engine, Hears, LOCAL, Microphone, Place, Ready, Secret, YOUR_SERVER,
};

/// What a process is started with to listen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Launch {
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
}

/// What a process that only listens has no use for.
const NOT_NEEDED: [&str; 4] = [
    "--no-lsp",
    "--no-skills",
    "--no-rules",
    "--no-context-files",
];
/// What PulseAudio and PipeWire take the microphone's name from.
const SOURCE: &str = "PULSE_SOURCE";

/// OMP has a setting and a variable for how precise a model is, which comes
/// before the one it has for each engine. Another precision is other files
/// than those the app looks for, so neither is to hold.
const PRECISION: &str = "PI_TINY_DTYPE";

fn own_precision() -> Value {
    json!({ "tinyModelDtype": "default" })
}

/// Where the files for OMP are.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// The files for OMP go into `folder` from now on, the app's own.
pub(crate) fn keep_files_in(folder: &Path) {
    // Every app there is in this process has the same one.
    let _ = FOLDER.set(folder.join("voice"));
}

#[cfg(not(test))]
fn folder() -> PathBuf {
    let kept = FOLDER.get().cloned();
    kept.unwrap_or_else(|| env::temp_dir().join(format!("618code-voice-{}", std::process::id())))
}

/// One for all tests, which go on side by side: none of them can clear it,
/// nor have it in a folder that goes as it ends.
#[cfg(test)]
fn folder() -> PathBuf {
    env::current_dir().unwrap().join("target/618code-voice")
}

/// The arguments and the environment of a process that listens as `voice`
/// says. It asks the system for the microphone and writes files: not on the
/// UI's thread.
pub(crate) fn launch(voice: &Voice) -> Result<Launch, String> {
    if !voice.microphone.is_empty() {
        let printed = Installed(&PROGRAM).microphones();
        let name = &voice.microphone;
        connected(name, &printed.unwrap_or_default())?;
    }
    launch_in(&folder(), voice)
}

/// Whether the microphone the system calls `name` is among those `printed`.
/// Where it is not, the sound server would take its default one and say
/// nothing: another room could be listened to than the user thinks.
fn connected(name: &str, printed: &str) -> Result<(), String> {
    let sources: Value = serde_json::from_str(printed).unwrap_or_default();
    let mut sources = sources.as_array().into_iter().flatten();
    if sources.any(|source| source["name"] == name) {
        return Ok(());
    }
    Err(
        "The microphone you chose is not connected. Connect it, or choose another in \
         Settings, Voice."
            .to_owned(),
    )
}

fn launch_in(folder: &Path, voice: &Voice) -> Result<Launch, String> {
    if voice.engine.is_empty() {
        return Err("Choose first what turns speech into text.".to_owned());
    }
    // OMP finds the language out where it is told none.
    let language = match voice.language.as_str() {
        ANY_LANGUAGE => "",
        language => language,
    };
    let overlay = json!({
        "stt": { "enabled": true, "language": language, "submitTrigger": "never" },
        "providers": own_precision(),
        "modelRoles": { "dictation": voice.engine.as_str() },
        // What was said goes to no other engine where this one fails. One that
        // OMP does not have it replaces all the same: only one it told of, by
        // its whole name, is to be asked for.
        "retry": { "fallbackChains": { "dictation": [] } },
    });
    let overlay = write(folder, "listen.yml", &overlay.to_string())?;
    let mut args: Vec<String> = ["--mode", "rpc-ui", "--no-session"]
        .into_iter()
        .chain(NOT_NEEDED)
        .map(str::to_owned)
        .collect();
    args.extend(["--config".to_owned(), overlay]);
    if let Some(server) = &voice.server
        && server.selector() == voice.engine
    {
        let extension = write(folder, "server.js", &extension(server))?;
        args.extend(["--extension".to_owned(), extension]);
    }
    let microphone =
        (!voice.microphone.is_empty()).then(|| (SOURCE.to_owned(), voice.microphone.to_string()));
    let precision = (PRECISION.to_owned(), String::new());
    Ok(Launch {
        args,
        env: microphone.into_iter().chain([precision]).collect(),
    })
}

/// What tells OMP of the server. A provider without a way to log in would
/// have the key in here; one with it takes the key that OMP keeps, and
/// `none` where it has none.
fn extension(server: &Server) -> String {
    let provider = json!({
        "baseUrl": server.address.as_str(),
        "api": "openai-transcriptions",
        "apiKey": "none",
        "models": [{
            "id": server.model.as_str(),
            "name": server.model.as_str(),
            "api": "openai-transcriptions",
            "reasoning": false,
            "input": ["text"],
            "cost": { "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0 },
            "contextWindow": 1,
            "maxTokens": 1,
        }],
    });
    format!(
        "const oauth = {{\n  name: {name},\n  async login() {{ throw new Error(\"Its key is set in \
         618code.\"); }},\n  async refreshToken(key) {{ return key; }},\n  getApiKey(key) {{ \
         return key.access; }},\n}};\nexport default (pi) => pi.registerProvider({id}, {{ \
         ...{provider}, oauth }});\n",
        name = json!(YOUR_SERVER),
        id = json!(server.provider()),
    )
}

/// Writes the file for nobody but the user to read, and tells where it is.
/// OMP follows the file as it changes, so it changes at once or not at all.
pub(super) fn write(folder: &Path, name: &str, contents: &str) -> Result<String, String> {
    let failed = |error: io::Error| format!("The settings for OMP cannot be written: {error}");
    let at = folder.join(name);
    if fs::read_to_string(&at).is_ok_and(|now| now == contents) {
        return Ok(at.to_string_lossy().into_owned());
    }
    // Two may be at it at once.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let next = folder.join(format!("{name}.{}.{count}", std::process::id()));
    private_folder(folder)
        .and_then(|()| private_file(&next, contents))
        .and_then(|()| fs::rename(&next, &at))
        .map_err(failed)?;
    Ok(at.to_string_lossy().into_owned())
}

/// Writes a file for OMP that has nothing to do with speech.
pub(super) fn keep(name: &str, contents: &str) -> Result<String, String> {
    write(&folder(), name, contents)
}

/// Where a file of this name goes that only the app is to read.
pub(super) fn file(name: &str) -> Result<PathBuf, String> {
    let folder = folder();
    private_folder(&folder)
        .map_err(|error| format!("{} cannot be made: {error}", folder.display()))?;
    Ok(folder.join(name))
}

#[cfg(unix)]
fn private_folder(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700).create(folder)
}

#[cfg(unix)]
fn private_file(at: &Path, contents: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    let mut file = options
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(at)?;
    file.write_all(contents.as_bytes())
}

/// Elsewhere what is under the user's folder is the user's alone.
#[cfg(not(unix))]
fn private_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(not(unix))]
fn private_file(at: &Path, contents: &str) -> io::Result<()> {
    fs::write(at, contents)
}

/// Asks OMP which engines there are. It waits for the answer.
pub(crate) fn list(omp: &dyn Programs) -> Result<Vec<Engine>, String> {
    let printed = omp.ask(&["models", "--kind", "stt", "--json"])?;
    let cache = known::cache();
    read(&printed, |id| match Known::of(id) {
        Some(known) => known.ready(&cache),
        None if downloads::is_there(omp, id) => Ready::Yes,
        None => Ready::Missing(0),
    })
}

/// The engines that are `printed`; `ready` tells of one on this computer,
/// by its id.
fn read(printed: &str, ready: impl Fn(&str) -> Ready) -> Result<Vec<Engine>, String> {
    let told: Value = serde_json::from_str(printed)
        .map_err(|error| format!("OMP's speech engines cannot be read: {error}"))?;
    let models = told["models"].as_array().into_iter().flatten();
    let mut engines: Vec<Engine> = models
        .filter(|model| model["kind"] == "stt")
        .filter_map(|model| engine(model, &ready))
        .collect();
    // The app's order for those it knows, and OMP's for the others.
    engines.sort_by_key(|of| match of.selector.split_once('/') {
        Some((LOCAL, id)) => known::place(id),
        _ => usize::MAX,
    });
    Ok(engines)
}

fn engine(model: &Value, ready: impl Fn(&str) -> Ready) -> Option<Engine> {
    let selector: SharedString = model["selector"].as_str()?.to_owned().into();
    let name = model["name"].as_str()?.to_owned();
    let (provider, id) = selector.split_once('/')?;
    if provider == LOCAL {
        let known = Known::of(id);
        return Some(Engine {
            name: name.into(),
            about: known.map_or("", |of| of.about).into(),
            place: Place::Here,
            hears: known.map_or(Hears::Told, |of| of.hears),
            ready: ready(id),
            selector,
        });
    }
    // One that passes it on tells whose it is.
    let maker = id.split_once('/').map(|(maker, _)| written(maker));
    Some(Engine {
        name: name.into(),
        about: maker.unwrap_or_default(),
        place: Place::Cloud(written(provider)),
        hears: Hears::Told,
        ready: Ready::Yes,
        selector,
    })
}

/// Has OMP keep the key of the provider, in place of the one it has. It goes
/// there over the input, where nobody sees it.
pub(crate) fn keep_key(omp: &dyn Programs, provider: &str, key: &Secret) -> Result<(), String> {
    let credential = json!({ "type": "api_key", "key": key.tell(), "source": "login" });
    let given = json!({
        "version": 1,
        "credentials": [{ "provider": provider, "credential": credential }],
    });
    let ran = omp.run(&["auth", "import", "-"], &[], &given.to_string())?;
    if ran.succeeded {
        return Ok(());
    }
    let why = last_words(&ran.complaint);
    let why = why.strip_prefix("error: ").unwrap_or(&why);
    Err(format!("OMP did not keep the key: {why}"))
}

/// The microphones there are, but for what only listens to a loudspeaker;
/// none where the system does not tell.
pub(crate) fn microphones(omp: &dyn Programs) -> Vec<Microphone> {
    let printed = omp
        .microphones()
        .inspect_err(|error| log::info!("618code: the microphones are not known: {error}"));
    let told: Value = serde_json::from_str(&printed.unwrap_or_default()).unwrap_or_default();
    let sources = told.as_array().into_iter().flatten();
    sources
        .filter(|source| source["properties"]["device.class"] != "monitor")
        .filter_map(|source| {
            let id = source["name"].as_str()?;
            let name = source["description"].as_str().unwrap_or(id);
            Some(Microphone {
                id: id.to_owned().into(),
                name: name.to_owned().into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
