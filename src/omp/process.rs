//! OMP as a program: one process for each thread that is used, which speaks
//! its RPC protocol (a JSON object a line) over its pipes, one that writes
//! down speech ([`super::voice`]), and the short runs that answer one
//! question. Another agent that speaks over its pipes in the same way is run
//! by this too, as a [`Program`] of its own.
//!
//! Every process has two threads of its own, one that writes and one that
//! reads: nothing here holds up the UI. It ends as its [`Pipe`] is dropped:
//! OMP and Pi leave once nothing can write to them any more, whatever they
//! were doing. One that hangs does not, and is killed where it may not stay
//! ([`Ends`]).

use std::any::Any;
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

use super::{own, sessions, sound};
use crate::programs;

/// A program an agent is, on whichever computer: the first of its name on the
/// `PATH`, as a terminal of the user's would run it.
pub(crate) struct Program {
    /// As it is written.
    pub(crate) name: &'static str,
    pub(crate) file: &'static str,
    /// The variable that names another one to run in its place.
    pub(crate) named_by: &'static str,
    /// Where it is looked for after the `PATH`, in the user's folder: an app
    /// started from the desktop may not have the shell's.
    pub(crate) homes: &'static [&'static str],
    /// Where it keeps its conversations on this computer.
    pub(crate) sessions: fn() -> PathBuf,
    /// It runs code that it finds in the folder it is started in, without a
    /// question ([`super::brought`]).
    pub(crate) loads_code: bool,
    /// Where it was found, which is looked up once.
    pub(crate) found: OnceLock<PathBuf>,
}

pub(crate) static PROGRAM: Program = Program {
    name: "OMP",
    file: "omp",
    named_by: "OMP_BIN",
    homes: &[
        ".local/share/tern/omp/bin/omp",
        ".local/bin/omp",
        ".bun/bin/omp",
        ".omp/bin/omp",
    ],
    sessions: sessions::folder,
    loads_code: true,
    found: OnceLock::new(),
};

impl Program {
    fn at(&self) -> Result<&Path, String> {
        if let Some(at) = self.found.get() {
            return Ok(at);
        }
        let named = || std::env::var_os(self.named_by).map(PathBuf::from);
        let on_path =
            || programs::on_path(&std::env::var_os("PATH").unwrap_or_default(), self.file);
        let at_home = || {
            let home = std::env::home_dir()?;
            let mut homes = self.homes.iter().map(|at| home.join(at));
            homes.find(|at| programs::can_run(at))
        };
        // One that is not there may be installed while the app runs.
        let at = named()
            .or_else(on_path)
            .or_else(at_home)
            .ok_or_else(|| format!("{} was not found on this computer.", self.name))?;
        Ok(self.found.get_or_init(|| at))
    }
}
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

/// How an agent is reached: its program, or what a test puts in its place.
/// What makes and plays sound, and finds microphones, is asked of OMP's only.
pub(crate) trait Programs: Send + Sync {
    /// Where the program is, where there is one.
    fn path(&self) -> Option<String>;

    /// Whether it runs code that it finds in the folder it is started in.
    fn loads_code(&self) -> bool;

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

    /// Runs it with `args`, with `env` besides what the app was started
    /// with, and gives it `input`. It waits for its end. As all runs that
    /// are for no project, it is where nothing is ([`own::nowhere`]).
    fn run(&self, args: &[&str], env: &[(String, String)], input: &str) -> Result<Ran, String>;

    /// What it prints when it is run with `args`. It waits for that.
    fn ask(&self, args: &[&str]) -> Result<String, String> {
        let ran = self.run(args, &[], "")?;
        if ran.succeeded {
            Ok(ran.printed)
        } else {
            Err(last_words(&ran.complaint))
        }
    }

    /// The same, where it is no use after `patience`: it is killed then, with
    /// all it started.
    fn ask_within(&self, args: &[&str], patience: Duration) -> Result<String, String>;

    /// Runs it with `args` and gives it `input`, without waiting: `ended` is
    /// told what came of it, from another thread. It is killed, with all it
    /// started, as what this returns is dropped.
    fn begin(&self, args: &[&str], input: &str, ended: Ended) -> Result<Box<dyn Any>, String>;

    /// The same of what plays `samples` ([`super::sound`]).
    fn play(&self, samples: Vec<u8>, ended: Ended) -> Result<Box<dyn Any>, String>;

    /// What the sound server tells of the microphones, as `pactl` prints it.
    /// It waits for that.
    fn microphones(&self) -> Result<String, String>;

    /// The folder OMP keeps its conversations in.
    fn sessions(&self) -> PathBuf;
}

/// What came of a run.
#[derive(Debug, Default)]
pub(crate) struct Ran {
    pub(crate) printed: String,
    pub(crate) complaint: String,
    pub(crate) succeeded: bool,
}

pub(crate) type Heard = Box<dyn Fn(Frame) + Send>;
/// Is told whether a run did what it was to, or what it complained of last.
pub(crate) type Ended = Box<dyn FnOnce(Result<(), String>) + Send>;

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
        /// It is for the turn that runs, if one still does.
        steers: bool,
    },
}

/// The program on this computer.
pub(crate) struct Installed(pub(crate) &'static Program);

impl Installed {
    /// A run that has nothing to do with any project.
    fn anywhere(&self, args: &[&str]) -> Result<Command, String> {
        let mut command = Command::new(self.0.at()?);
        command.args(args).current_dir(own::nowhere()?);
        Ok(command)
    }
}

impl Programs for Installed {
    fn path(&self) -> Option<String> {
        Some(self.0.at().ok()?.to_string_lossy().into_owned())
    }

    fn loads_code(&self) -> bool {
        self.0.loads_code
    }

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
        let mut command = Command::new(self.0.at()?);
        command
            .args(args)
            .envs(env.iter().map(|(name, value)| (name, value)))
            .current_dir(folder);
        Ok(Box::new(open(command, self.0.name, ends, heard)?))
    }

    fn run(&self, args: &[&str], env: &[(String, String)], input: &str) -> Result<Ran, String> {
        let failed = |error| format!("{} did not start: {error}", self.0.name);
        let mut child = self
            .anywhere(args)?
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

    fn ask_within(&self, args: &[&str], patience: Duration) -> Result<String, String> {
        printed_within(self.anywhere(args)?, self.0.name, patience)
    }

    fn begin(&self, args: &[&str], input: &str, ended: Ended) -> Result<Box<dyn Any>, String> {
        Ok(Box::new(begin(
            self.anywhere(args)?,
            self.0.name,
            input.into(),
            ended,
        )?))
    }

    fn play(&self, samples: Vec<u8>, ended: Ended) -> Result<Box<dyn Any>, String> {
        Ok(Box::new(begin(sound::player(), "paplay", samples, ended)?))
    }

    fn microphones(&self) -> Result<String, String> {
        let output = Command::new("pactl")
            .args(["-f", "json", "list", "sources"])
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("pactl did not start: {error}"))?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn sessions(&self) -> PathBuf {
        (self.0.sessions)()
    }
}

/// Starts what is `called` so with pipes; `apart`, it can be killed with all
/// it started.
fn spawn(mut command: Command, called: &str, apart: bool) -> Result<Child, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    if apart {
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
    }
    #[cfg(not(unix))]
    let _ = apart;
    command
        .spawn()
        .map_err(|error| format!("{called} did not start: {error}"))
}

/// A run that is killed as this is dropped.
struct Run(Running);

impl Drop for Run {
    fn drop(&mut self) {
        self.0.kill();
    }
}

fn begin(command: Command, called: &str, input: Vec<u8>, ended: Ended) -> Result<Run, String> {
    let mut child = spawn(command, called, true)?;
    let stdin = child.stdin.take();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let running = Running(Arc::new(Mutex::new(child)));
    let run = Run(running.clone());
    thread::spawn(move || {
        let complaints = thread::spawn(move || text(stderr));
        // It is no matter what it prints, but that it can.
        let printed = thread::spawn(move || text(stdout));
        // One that does not read it says itself what it is about.
        drop(stdin.map(|mut to| to.write_all(&input)));
        let complaint = complaints.join().unwrap_or_default();
        let _ = printed.join();
        while !running.is_gone() {
            thread::sleep(LOOKS);
        }
        ended(if running.succeeded() {
            Ok(())
        } else {
            Err(last_words(&complaint))
        });
    });
    Ok(run)
}

/// What `command` prints, if it does within `patience`; else it is killed.
fn printed_within(command: Command, called: &str, patience: Duration) -> Result<String, String> {
    let mut child = spawn(command, called, true)?;
    drop(child.stdin.take());
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let run = Run(Running(Arc::new(Mutex::new(child))));
    let (says, printed) = channel();
    let (complains, complaint) = channel();
    // Nobody hears them where it took too long.
    thread::spawn(move || drop(says.send(text(stdout))));
    thread::spawn(move || drop(complains.send(text(stderr))));
    let printed = printed.recv_timeout(patience);
    let printed = printed.map_err(|_| format!("{called} did not answer."))?;
    if run.0.leaves(LEAVES) && run.0.succeeded() {
        return Ok(printed);
    }
    let complaint = complaint.recv_timeout(LEAVES).unwrap_or_default();
    Err(last_words(&complaint))
}

/// All that comes out of `from`, until its end.
fn text(from: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(mut from) = from {
        // What came before it broke is told.
        let _ = from.read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn open(command: Command, called: &'static str, ends: Ends, heard: Heard) -> Result<Lines, String> {
    let mut child = spawn(command, called, ends == Ends::Soon)?;
    let stdin = child.stdin.take().ok_or("it has no input")?;
    let (lines, to_write) = channel();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let running = Running(Arc::new(Mutex::new(child)));
    let leash = (ends == Ends::Soon).then(|| running.clone());
    thread::spawn(move || write(stdin, &to_write));
    thread::spawn(move || read(called, stdout, stderr, &running, &heard));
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

    /// Whether it is gone, and did what it was to.
    fn succeeded(&self) -> bool {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        matches!(child.try_wait(), Ok(Some(status)) if status.success())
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
            log::warn!("618code: one that hangs is not ended: {error}");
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

fn write(mut stdin: ChildStdin, lines: &Receiver<Line>) {
    for line in lines {
        let mut line = match line {
            Line::Json(line) => line,
            Line::Prompt {
                id,
                text,
                files,
                steers,
            } => {
                let mut prompt = prompt(&id, text, &files);
                if steers {
                    prompt["streamingBehavior"] = "steer".into();
                }
                prompt
            }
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
    let mut others = Vec::new();
    for file in files {
        match image(file) {
            Some(image) => images.push(image),
            None => others.push(file.as_str()),
        }
    }
    name_files(&mut text, &others);
    let mut prompt = json!({ "id": id, "type": "prompt", "message": text });
    if !images.is_empty() {
        prompt["images"] = images.into();
    }
    prompt
}

/// What an image that was sent without a word is in a past.
pub(crate) const AN_IMAGE: &str = "(an image)";

/// Names files under a message.
pub(super) fn name_files(text: &mut String, files: &[&str]) {
    if files.is_empty() {
        return;
    }
    if !text.trim().is_empty() {
        text.push_str("\n\n");
    }
    text.push_str("Attached files:");
    for file in files {
        text.push_str("\n- ");
        text.push_str(file);
    }
}

/// The text of a message as the agent gets it, if its images can be read.
pub(crate) fn with_files(text: &str, files: &[String]) -> String {
    let mut text = text.to_owned();
    let others = files.iter().filter(|file| kind_of(file).is_none());
    let others: Vec<&str> = others.map(String::as_str).collect();
    name_files(&mut text, &others);
    text
}

/// Which kind of image the file is, by its name.
fn kind_of(file: &str) -> Option<&'static str> {
    let extension = Path::new(file).extension()?.to_str()?;
    let mut images = IMAGES.iter();
    let (_, kind) = images.find(|(of, _)| extension.eq_ignore_ascii_case(of))?;
    Some(kind)
}

fn image(file: &str) -> Option<Value> {
    let kind = kind_of(file)?;
    let bytes = std::fs::read(file)
        .inspect_err(|error| log::warn!("618code: {file} cannot be read: {error}"))
        .ok()?;
    Some(json!({ "type": "image", "mimeType": kind, "data": BASE64_STANDARD.encode(bytes) }))
}

fn read(
    called: &str,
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
                Err(error) => {
                    log::warn!("618code: a line of {called} is passed over: {error}");
                }
            }
            line.clear();
        }
    }
    while !running.is_gone() {
        thread::sleep(LOOKS);
    }
    let complaint = complaints.and_then(|complaints| complaints.join().ok());
    let complaint = complaint.unwrap_or_default();
    heard(Frame::Gone(
        reason(&complaint).map_or_else(|| format!("{called} stopped."), str::to_owned),
    ));
}

/// The first line of what is said at the end: the advice after it is for a
/// terminal, and what was warned of before it is not why.
fn reason(complaint: &str) -> Option<&str> {
    let mut said = complaint.lines().map(str::trim);
    said.find(|line| !(line.is_empty() || line.starts_with("at ") || line.starts_with("Warning:")))
}

pub(super) fn last_words(complaint: &str) -> String {
    reason(complaint).unwrap_or("OMP stopped.").to_owned()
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
        // As Pi 1.10 says it.
        let said = "Warning: No project session found with id 'x'; creating a new session with \
                    that id.\nError: Model \"a/b\" not found.\n";
        assert_eq!(reason(said), Some("Error: Model \"a/b\" not found."));
        assert_eq!(reason("Warning: No models match\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_run_tells_its_end_and_is_killed_as_it_is_dropped() {
        let (says, ended) = channel();
        let start = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            let says = says.clone();
            let says = Box::new(move |how| drop(says.send(how)));
            begin(command, "sh", b"hello".to_vec(), says).unwrap()
        };
        let soon = Duration::from_secs(2);
        let run = start("test \"$(cat)\" = hello");
        assert_eq!(ended.recv_timeout(soon), Ok(Ok(())));
        drop(run);
        let run = start("echo; echo why >&2; exit 1");
        assert_eq!(ended.recv_timeout(soon), Ok(Err("why".to_owned())));
        drop(run);
        drop(start("sleep 60; sleep 60"));
        assert!(matches!(ended.recv_timeout(soon), Ok(Err(_))));
    }

    #[cfg(unix)]
    #[test]
    fn one_that_is_to_answer_in_time_is_killed_after_it() {
        let ask = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            printed_within(command, "sh", Duration::from_millis(300))
        };
        assert_eq!(ask("cat; echo hello"), Ok("hello\n".to_owned()));
        assert_eq!(ask("echo; echo why >&2; exit 1"), Err("why".to_owned()));
        let began = Instant::now();
        // What it started has its output too.
        let hangs = ask("sleep 60; sleep 60");
        assert_eq!(hangs, Err("sh did not answer.".to_owned()));
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn a_run_for_no_project_is_where_nothing_is() {
        let pwd = Program {
            name: "pwd",
            file: "pwd",
            named_by: "",
            homes: &[],
            sessions: PathBuf::new,
            loads_code: false,
            found: OnceLock::from(PathBuf::from("/usr/bin/env")),
        };
        let pwd = Installed(Box::leak(Box::new(pwd)));
        let nowhere = own::nowhere().unwrap();
        let nowhere = Ok(format!("{}\n", nowhere.display()));
        assert_eq!(pwd.ask(&["pwd"]), nowhere);
        assert_eq!(pwd.ask_within(&["pwd"], Duration::from_secs(10)), nowhere);
        let (says, ended) = channel();
        let here = [
            "sh",
            "-c",
            "test -z \"$(ls -A)\" && case $PWD in *nowhere) ;; *) exit 1; esac",
        ];
        let run = pwd.begin(&here, "", Box::new(move |how| drop(says.send(how))));
        assert_eq!(ended.recv_timeout(Duration::from_secs(10)), Ok(Ok(())));
        drop(run);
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
            let pipe = open(command, "sh", Ends::Soon, says).unwrap();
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
