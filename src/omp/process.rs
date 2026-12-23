//! OMP as a program: one process for each thread that is used, which speaks
//! its RPC protocol (a JSON object a line) over its pipes, and the short
//! runs that answer one question.
//!
//! Every process has two threads of its own, one that writes and one that
//! reads: nothing here holds up the UI. It ends as its [`Pipe`] is dropped:
//! OMP leaves once nothing can write to it any more, whatever it was doing.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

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
    /// Starts a process with `args` in `folder`. `heard` is told what it
    /// says, from another thread, and last that it is gone.
    fn start(&self, folder: &str, args: &[String], heard: Heard) -> Result<Box<dyn Pipe>, String>;

    /// What OMP prints when it is run with `args`. It waits for that.
    fn ask(&self, args: &[&str]) -> Result<String, String>;
}

pub(crate) type Heard = Box<dyn Fn(Frame) + Send>;

/// The way to a process, which ends as this is dropped.
pub(crate) trait Pipe {
    fn send(&self, line: Line);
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
    fn start(&self, folder: &str, args: &[String], heard: Heard) -> Result<Box<dyn Pipe>, String> {
        if !Path::new(folder).is_dir() {
            return Err(format!("{folder} is not there."));
        }
        let mut child = Command::new(program()?)
            .args(args)
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("OMP did not start: {error}"))?;
        let stdin = child.stdin.take().ok_or("OMP has no input")?;
        let (lines, to_write) = channel();
        thread::spawn(move || write(stdin, &to_write));
        thread::spawn(move || read(child, &heard));
        Ok(Box::new(Lines(lines)))
    }

    fn ask(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new(program()?)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("OMP did not start: {error}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(last_words(&String::from_utf8_lossy(&output.stderr)))
        }
    }
}

struct Lines(Sender<Line>);

impl Pipe for Lines {
    fn send(&self, line: Line) {
        // One that is gone says so itself.
        let _ = self.0.send(line);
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
            let name = format!("omp{}", std::env::consts::EXE_SUFFIX);
            let path = std::env::var_os("PATH").unwrap_or_default();
            let on_path = std::env::split_paths(&path).map(|folder| folder.join(&name));
            let home = std::env::home_dir().unwrap_or_default();
            on_path
                .chain(HOMES.iter().map(|at| home.join(at)))
                .find(|at| at.is_file())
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

fn read(mut child: Child, heard: &Heard) {
    let complaints = child.stderr.take().map(|stderr| {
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
    if let Some(stdout) = child.stdout.take() {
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
    let _ = child.wait();
    let complaint = complaints.and_then(|complaints| complaints.join().ok());
    heard(Frame::Gone(last_words(&complaint.unwrap_or_default())));
}

/// The first line of what is said at the end: the advice after it is for a
/// terminal.
fn last_words(complaint: &str) -> String {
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
}
