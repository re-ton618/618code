//! OMP as a program: one process for each thread that is used, which speaks
//! its RPC protocol (a JSON object a line) over its pipes, one that writes
//! down speech ([`super::voice`]), and the short runs that answer one
//! question.
//!
//! Every process has two threads of its own, one that writes and one that
//! reads: nothing here holds up the UI. It ends as its [`Pipe`] is dropped:
//! OMP leaves once nothing can write to it any more, whatever it was doing.
//! One that hangs does not, and is killed where it may not stay ([`Ends`]).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

use crate::programs;

/// Where OMP is looked for after the `PATH`, in the user's folder: an app
/// started from the desktop does not have the shell's.
const HOMES: [&str; 4] = [
    ".local/share/tern/omp/bin/omp",
    ".local/bin/omp",
    ".bun/bin/omp",
    ".omp/bin/omp",
];
/// The least of what a process complained of that is kept, in bytes.
const COMPLAINT: usize = 4_096;
/// How long one that is to be gone has to leave by itself.
const LEAVES: Duration = Duration::from_secs(1);
/// How often it is looked whether it did.
const LOOKS: Duration = Duration::from_millis(20);
/// The images that go with a message as such; other files are named in it.
const IMAGES: [(&str, &str); 5] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// How OMP is reached: the program, or what a test puts in its place.
pub(crate) trait Programs: Send + Sync {
    /// Starts a process with `args` in `folder`, and `env` over the app's own
    /// environment. `heard` is told what it says, from another thread, and
    /// last that it is gone.
    fn start(
        &self,
        folder: &str,
        args: &[String],
        env: &[(String, String)],
        ends: Ends,
        heard: Heard,
    ) -> Result<Box<dyn Pipe>, String>;

    /// Runs OMP with `args`, with `env` besides what the app was started
    /// with, and gives it `input`. It waits for its end.
    fn run(&self, args: &[&str], env: &[(String, String)], input: &str) -> Result<Ran, String>;

    /// What OMP prints when it is run with `args`. It waits for that.
    fn ask(&self, args: &[&str]) -> Result<String, String> {
        let ran = self.run(args, &[], "")?;
        if ran.succeeded {
            Ok(ran.printed)
        } else {
            Err(last_words(&ran.complaint))
        }
    }

    /// What the sound server tells of the microphones, as `pactl` prints it.
    /// It waits for that.
    fn microphones(&self) -> Result<String, String>;
}

/// What came of a run.
#[derive(Debug, Default)]
pub(crate) struct Ran {
    pub(crate) printed: String,
    pub(crate) complaint: String,
    pub(crate) succeeded: bool,
}

pub(crate) type Heard = Box<dyn Fn(Frame) + Send>;

/// How a process ends once its pipe is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ends {
    /// In its own time: it has a session to save.
    ByItself,
    /// In a moment, or it is killed: it has nothing to save, and may have the
    /// microphone.
    Soon,
}

/// The way to a process, which ends as this is dropped.
pub(crate) trait Pipe {
    fn send(&self, line: Line);

    /// Ends it at once, where it is one that ends [`Ends::Soon`].
    fn kill(&self);
}

/// What a process says.
#[derive(Debug)]
pub(crate) enum Frame {
    Said(Value),
    /// It ended, and what it complained of last.
    Gone(String),
}

/// What it is told.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    Json(Value),
    /// A message with files, which are read as it is written.
    Prompt {
        id: String,
        text: String,
        files: Vec<String>,
    },
}

/// The program on this computer.
pub(crate) struct Installed;

impl Programs for Installed {
    fn start(
        &self,
        folder: &str,
        args: &[String],
        env: &[(String, String)],
        ends: Ends,
        heard: Heard,
    ) -> Result<Box<dyn Pipe>, String> {
        if !Path::new(folder).is_dir() {
            return Err(format!("{folder} is not there."));
        }
        let mut command = Command::new(program()?);
        command
            .args(args)
            .envs(env.iter().map(|(name, value)| (name, value)))
            .current_dir(folder);
        Ok(Box::new(open(command, ends, heard)?))
    }

    fn run(&self, args: &[&str], env: &[(String, String)], input: &str) -> Result<Ran, String> {
        let failed = |error| format!("OMP did not start: {error}");
        let mut child = Command::new(program()?)
            .args(args)
            .envs(env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        // One that does not read it says itself what it is about.
        let given = child
            .stdin
            .take()
            .map(|mut to| to.write_all(input.as_bytes()));
        drop(given);
        let output = child.wait_with_output().map_err(failed)?;
        Ok(Ran {
            printed: String::from_utf8_lossy(&output.stdout).into_owned(),
            complaint: String::from_utf8_lossy(&output.stderr).into_owned(),
            succeeded: output.status.success(),
        })
    }

    fn microphones(&self) -> Result<String, String> {
        let output = Command::new("pactl")
            .args(["-f", "json", "list", "sources"])
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("pactl did not start: {error}"))?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

fn open(mut command: Command, ends: Ends, heard: Heard) -> Result<Lines, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // To be killed with all it started.
    #[cfg(unix)]
    if ends == Ends::Soon {
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("OMP did not start: {error}"))?;
    let stdin = child.stdin.take().ok_or("OMP has no input")?;
    let (lines, to_write) = channel();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let running = Running(Arc::new(Mutex::new(child)));
    let leash = (ends == Ends::Soon).then(|| running.clone());
    thread::spawn(move || write(stdin, &to_write));
    thread::spawn(move || read(stdout, stderr, &running, &heard));
    Ok(Lines { lines, leash })
}

/// A process that may still run.
#[derive(Clone)]
struct Running(Arc<Mutex<Child>>);

impl Running {
    fn is_gone(&self) -> bool {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // One that cannot be asked is not there.
        !matches!(child.try_wait(), Ok(None))
    }

    /// Whether it left by itself within `patience`.
    fn leaves(&self, patience: Duration) -> bool {
        let until = Instant::now() + patience;
        while !self.is_gone() {
            if Instant::now() >= until {
                return false;
            }
            thread::sleep(LOOKS);
        }
        true
    }

    fn kill(&self) {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Its number may be another's once it is gone.
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        #[cfg(unix)]
        let killed = rustix::process::kill_process_group(
            rustix::process::Pid::from_child(&child),
            rustix::process::Signal::KILL,
        );
        #[cfg(not(unix))]
        let killed = child.kill();
        if let Err(error) = killed {
            log::warn!("618code: an OMP that hangs is not ended: {error}");
        }
        // It is gone at once then.
        let _ = child.wait();
    }
}

struct Lines {
    lines: Sender<Line>,
    /// It is not to stay on.
    leash: Option<Running>,
}

impl Pipe for Lines {
    fn send(&self, line: Line) {
        // One that is gone says so itself.
        let _ = self.lines.send(line);
    }

    fn kill(&self) {
        if let Some(running) = &self.leash {
            running.kill();
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        if let Some(running) = self.leash.take() {
            thread::spawn(move || {
                if !running.leaves(LEAVES) {
                    running.kill();
                }
            });
        }
    }
}

/// The program: what `OMP_BIN` names, or where one is.
fn program() -> Result<&'static Path, String> {
    static PROGRAM: OnceLock<Option<PathBuf>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| {
            if let Some(named) = std::env::var_os("OMP_BIN") {
                return Some(named.into());
            }
            let path = std::env::var_os("PATH").unwrap_or_default();
            programs::on_path(&path, "omp").or_else(|| {
                let home = std::env::home_dir()?;
                let mut homes = HOMES.iter().map(|at| home.join(at));
                homes.find(|at| programs::can_run(at))
            })
        })
        .as_deref()
        .ok_or_else(|| "OMP was not found on this computer.".to_owned())
}

fn write(mut stdin: ChildStdin, lines: &Receiver<Line>) {
    for line in lines {
        let mut line = match line {
            Line::Json(line) => line,
            Line::Prompt { id, text, files } => prompt(&id, text, &files),
        }
        .to_string();
        line.push('\n');
        if stdin.write_all(line.as_bytes()).is_err() || stdin.flush().is_err() {
            return;
        }
    }
}

/// The command that sends a message: its images are in it, and its other
/// files, which the agent reads itself, are named under it.
fn prompt(id: &str, mut text: String, files: &[String]) -> Value {
    let mut images = Vec::new();
    let mut named = Vec::new();
    for file in files {
        match image(file) {
            Some(image) => images.push(image),
            None => named.push(format!("- {file}")),
        }
    }
    if !named.is_empty() {
        let gap = if text.trim().is_empty() { "" } else { "\n\n" };
        text = format!("{text}{gap}Attached files:\n{}", named.join("\n"));
    }
    let mut prompt = json!({ "id": id, "type": "prompt", "message": text });
    if !images.is_empty() {
        prompt["images"] = images.into();
    }
    prompt
}

fn image(file: &str) -> Option<Value> {
    let extension = Path::new(file).extension()?.to_str()?;
    let (_, kind) = IMAGES
        .iter()
        .find(|(of, _)| extension.eq_ignore_ascii_case(of))?;
    let bytes = std::fs::read(file)
        .inspect_err(|error| log::warn!("618code: {file} cannot be read: {error}"))
        .ok()?;
    Some(json!({ "type": "image", "mimeType": kind, "data": BASE64_STANDARD.encode(bytes) }))
}

fn read(
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    running: &Running,
    heard: &Heard,
) {
    let complaints = stderr.map(|stderr| {
        thread::spawn(move || {
            let mut kept = VecDeque::new();
            let mut chunk = [0; COMPLAINT];
            let mut stderr = stderr;
            while let Ok(count @ 1..) = stderr.read(&mut chunk) {
                kept.extend(&chunk[..count]);
                kept.drain(..kept.len().saturating_sub(COMPLAINT));
            }
            String::from_utf8_lossy(kept.make_contiguous()).into_owned()
        })
    });
    if let Some(stdout) = stdout {
        let mut chunks = Chunks::default();
        let mut line = Vec::new();
        let mut stdout = BufReader::new(stdout);
        while let Ok(1..) = stdout.read_until(b'\n', &mut line) {
            match serde_json::from_slice(&line) {
                Ok(said) => {
                    if let Some(said) = chunks.whole(said) {
                        heard(Frame::Said(said));
                    }
                }
                Err(error) => log::warn!("618code: a line of OMP is passed over: {error}"),
            }
            line.clear();
        }
    }
    while !running.is_gone() {
        thread::sleep(LOOKS);
    }
    let complaint = complaints.and_then(|complaints| complaints.join().ok());
    heard(Frame::Gone(last_words(&complaint.unwrap_or_default())));
}

/// The first line of what is said at the end: the advice after it is for a
/// terminal.
pub(super) fn last_words(complaint: &str) -> String {
    let said = complaint.lines().map(str::trim);
    said.filter(|line| !line.is_empty())
        .find(|line| !line.starts_with("at "))
        .unwrap_or("OMP stopped.")
        .to_owned()
}

/// Puts together what is too long for a line of the protocol.
#[derive(Default)]
struct Chunks(Vec<u8>);

impl Chunks {
    /// What was said, unless it is a part of something with more to come.
    fn whole(&mut self, said: Value) -> Option<Value> {
        if said["type"] != "rpc_chunk" {
            return Some(said);
        }
        let (index, count) = (said["index"].as_u64()?, said["count"].as_u64()?);
        if index == 0 {
            self.0.clear();
        }
        let part = BASE64_STANDARD.decode(said["data"].as_str()?).ok()?;
        self.0.extend(part);
        if index + 1 < count {
            return None;
        }
        serde_json::from_slice(&std::mem::take(&mut self.0))
            .inspect_err(|error| log::warn!("618code: OMP was cut short: {error}"))
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_in_parts_is_put_together() {
        let said = json!({ "type": "response", "data": "a long one" });
        let bytes = said.to_string().into_bytes();
        let (first, second) = bytes.split_at(9);
        let part = |index, data: &[u8]| {
            json!({
                "type": "rpc_chunk", "chunkId": "1", "index": index, "count": 2,
                "byteLength": bytes.len(), "data": BASE64_STANDARD.encode(data),
            })
        };
        let mut chunks = Chunks::default();
        assert_eq!(chunks.whole(part(0, first)), None);
        assert_eq!(chunks.whole(part(1, second)), Some(said));
        let other = json!({ "type": "ready" });
        assert_eq!(chunks.whole(other.clone()), Some(other));
    }

    #[test]
    fn files_are_named_and_images_are_sent() {
        let image = std::env::temp_dir().join(format!("618code-{}.PNG", std::process::id()));
        std::fs::write(&image, b"abc").unwrap();
        let files = [
            image.to_str().unwrap().to_owned(),
            "/tmp/error.log".to_owned(),
        ];
        let sent = prompt("1", "Look".to_owned(), &files);
        std::fs::remove_file(&image).unwrap();
        assert_eq!(sent["message"], "Look\n\nAttached files:\n- /tmp/error.log");
        assert_eq!(
            sent["images"],
            json!([{ "type": "image", "mimeType": "image/png", "data": "YWJj" }])
        );
    }

    #[test]
    fn a_complaint_is_told_without_its_advice() {
        let said = "\nModel \"nope\" not found\n\nRun `omp models` to list all.\n";
        assert_eq!(last_words(said), "Model \"nope\" not found");
        assert_eq!(last_words(""), "OMP stopped.");
    }

    /// One that does not care that its input ended, and has started another.
    #[cfg(unix)]
    #[test]
    fn one_that_hangs_is_killed_as_its_pipe_goes_or_at_once() {
        for at_once in [false, true] {
            let (says, heard) = channel();
            let mut command = Command::new("sh");
            command.args(["-c", "echo '{\"type\":\"ready\"}'; sleep 60; sleep 60"]);
            let says = Box::new(move |frame| drop(says.send(frame)));
            let pipe = open(command, Ends::Soon, says).unwrap();
            let soon = LEAVES + Duration::from_secs(2);
            assert!(matches!(heard.recv_timeout(soon), Ok(Frame::Said(_))));
            if at_once {
                pipe.kill();
            }
            drop(pipe);
            assert!(matches!(heard.recv_timeout(soon), Ok(Frame::Gone(_))));
        }
    }
}
