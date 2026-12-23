//! The user's shell in pseudo-terminals. The shell of each leads a session
//! of its own, and everything that is started in it is of that session: it
//! all ends together ([`sessions`]).
//!
//! A shell has threads of its own that read it, write to it and wait for its
//! end: nothing here holds up the UI. What it writes waits in its [`Output`]
//! until the store takes it, and while that is full so does the program, as
//! one does that writes to a slow terminal. What a screen makes of it is in
//! [`screen`].

pub(crate) mod screen;
mod sessions;

use std::error::Error;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use nsh_base::TerminalSize;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// What a shell may have written that nobody took yet, in bytes: more than
/// is taken in a frame, so that a fast program is held up by no more than
/// the screen.
const MOST_WAITING: usize = 256 * 1024;
/// What is read at once. A pseudo-terminal of Linux gives no more than 4 KB.
const READ: usize = 16 * 1024;

/// What the programs in it are told of the terminal.
const TELLS: [(&str, &str); 5] = [
    ("TERM", "xterm-256color"),
    ("COLORTERM", "truecolor"),
    ("TERM_PROGRAM", "618code"),
    ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
    // Lines are to come as they are: the emulator knows no other set of
    // characters to draw them with.
    ("NCURSES_NO_UTF8_ACS", "1"),
];
/// Bash says with these as a command begins and how it ended, as fish does
/// by itself ([`screen::Told`]). What the user's own files add to the second
/// stays, and is told the same status.
const BASH_TELLS: [(&str, &str); 2] = [
    ("PS0", "\x1b]133;C\x07"),
    (
        "PROMPT_COMMAND",
        r#"{ _ended=$?; printf '\e]133;D;%s\a' "$_ended"; (exit "$_ended"); }"#,
    ),
];
/// What another terminal the app was started from said of itself.
const NOT_OURS: [&str; 6] = [
    "TERMINFO",
    "VTE_VERSION",
    "TMUX",
    "WINDOWID",
    "COLUMNS",
    "LINES",
];

/// How shells are started: this computer's, or what a test puts in their
/// place.
pub(crate) trait Shells: Send + Sync {
    /// Starts the user's shell in `folder` on a screen of `size`. What it
    /// writes, and at last that it is gone, goes to `output`.
    fn start(
        &self,
        folder: &str,
        size: TerminalSize,
        output: Arc<Output>,
    ) -> Result<Arc<dyn Shell>, String>;
}

/// A shell that was started.
pub(crate) trait Shell: Send + Sync {
    /// What the shell is called: "bash".
    fn name(&self) -> &str;

    /// Gives the program these bytes, as if they were typed.
    fn write(&self, bytes: Vec<u8>);

    fn resize(&self, size: TerminalSize);

    /// What has the terminal now. It asks the system.
    fn foreground(&self) -> Foreground;

    /// Ends the shell and all that was started in it, and waits for that.
    fn end(&self);
}

/// What has a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Foreground {
    /// The shell, which waits for a command, as far as is known.
    #[default]
    Shell,
    /// A program: its command line, where the system tells it. Windows does
    /// not even tell that there is one.
    #[cfg_attr(not(unix), allow(dead_code))]
    Program(Option<String>),
}

/// What a shell wrote and nobody took yet.
pub(crate) struct Output {
    waiting: Mutex<Waiting>,
    room: Condvar,
    /// Told as there is something to take, from another thread.
    heard: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct Waiting {
    bytes: Vec<u8>,
    /// Nobody takes it any more.
    closed: bool,
    gone: bool,
}

/// What is taken of an [`Output`] at once.
pub(crate) struct Taken {
    pub(crate) bytes: Vec<u8>,
    /// There is more.
    pub(crate) more: bool,
    /// The shell is gone.
    pub(crate) gone: bool,
}

impl Output {
    pub(crate) fn new(heard: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            waiting: Mutex::default(),
            room: Condvar::new(),
            heard: Box::new(heard),
        })
    }

    /// Adds what the shell wrote, once there is room for it.
    pub(crate) fn put(&self, bytes: &[u8]) {
        let waiting = locked(&self.waiting);
        let full = |waiting: &mut Waiting| waiting.bytes.len() >= MOST_WAITING && !waiting.closed;
        let mut waiting = self
            .room
            .wait_while(waiting, full)
            .unwrap_or_else(PoisonError::into_inner);
        if waiting.closed {
            return;
        }
        let news = waiting.bytes.is_empty();
        waiting.bytes.extend_from_slice(bytes);
        drop(waiting);
        if news {
            (self.heard)();
        }
    }

    /// The shell is gone.
    pub(crate) fn end(&self) {
        locked(&self.waiting).gone = true;
        (self.heard)();
    }

    /// Takes `most` bytes of what waits.
    pub(crate) fn take(&self, most: usize) -> Taken {
        let mut waiting = locked(&self.waiting);
        let count = waiting.bytes.len().min(most);
        let bytes = waiting.bytes.drain(..count).collect();
        self.room.notify_one();
        Taken {
            bytes,
            more: !waiting.bytes.is_empty(),
            gone: waiting.gone,
        }
    }

    /// Nobody takes it from now on: what is written yet is let go.
    pub(crate) fn close(&self) {
        let mut waiting = locked(&self.waiting);
        waiting.closed = true;
        waiting.bytes = Vec::new();
        self.room.notify_one();
    }
}

/// The user's shell on this computer.
pub(crate) struct Installed;

impl Shells for Installed {
    fn start(
        &self,
        folder: &str,
        size: TerminalSize,
        output: Arc<Output>,
    ) -> Result<Arc<dyn Shell>, String> {
        if !Path::new(folder).is_dir() {
            return Err(format!("{folder} is not there."));
        }
        Started::new(shell(folder), size, output)
            .map(|shell| Arc::new(shell) as Arc<dyn Shell>)
            .map_err(|error| format!("No terminal can be opened: {error}"))
    }
}

/// What a shell is told to do, in its order.
enum Tell {
    Write(Vec<u8>),
    Resize(TerminalSize),
}

struct Started {
    name: String,
    /// The process of the shell, which its session is named by.
    #[cfg(unix)]
    process: Option<u32>,
    #[cfg(not(unix))]
    killer: Mutex<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    #[cfg(unix)]
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    tells: Mutex<Sender<Tell>>,
}

impl Started {
    /// Starts what `shell` is, and is called.
    fn new(
        shell: (CommandBuilder, String),
        size: TerminalSize,
        output: Arc<Output>,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let pair = native_pty_system().openpty(pty_size(size))?;
        let (command, name) = shell;
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        #[cfg(unix)]
        let process = child.process_id();
        #[cfg(not(unix))]
        let killer = Mutex::new(child.clone_killer());

        let master = Arc::new(Mutex::new(pair.master));
        let (tells, told) = channel();
        let for_writer = master.clone();
        thread::spawn(move || write(writer, &for_writer, &told));
        let for_reader = output.clone();
        thread::spawn(move || read(reader, &for_reader));
        thread::spawn(move || wait(child, &output));
        Ok(Self {
            name,
            #[cfg(unix)]
            process,
            #[cfg(not(unix))]
            killer,
            #[cfg(unix)]
            master,
            tells: Mutex::new(tells),
        })
    }

    fn tell(&self, tell: Tell) {
        // One that is gone says so itself.
        let _ = locked(&self.tells).send(tell);
    }
}

impl Shell for Started {
    fn name(&self) -> &str {
        &self.name
    }

    fn write(&self, bytes: Vec<u8>) {
        self.tell(Tell::Write(bytes));
    }

    fn resize(&self, size: TerminalSize) {
        self.tell(Tell::Resize(size));
    }

    #[cfg(unix)]
    fn foreground(&self) -> Foreground {
        let leader = locked(&self.master).process_group_leader();
        let leader = leader.and_then(|leader| u32::try_from(leader).ok());
        match leader {
            Some(leader) if Some(leader) != self.process => {
                Foreground::Program(sessions::command_line(leader))
            }
            _ => Foreground::Shell,
        }
    }

    /// Windows does not tell.
    #[cfg(not(unix))]
    fn foreground(&self) -> Foreground {
        Foreground::Shell
    }

    #[cfg(unix)]
    fn end(&self) {
        if let Some(process) = self.process {
            sessions::end(process);
        }
    }

    /// What is in its console ends with that, as this is dropped.
    #[cfg(not(unix))]
    fn end(&self) {
        if let Err(error) = locked(&self.killer).kill() {
            log::debug!("618code: a shell is not ended: {error}");
        }
    }
}

/// What it guards, whatever became of the thread that had it.
fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        cols: size.cols,
        rows: size.rows,
        ..PtySize::default()
    }
}

/// What starts the user's shell in `folder`, as the terminals of the system
/// do, and what it is called.
fn shell(folder: &str) -> (CommandBuilder, String) {
    #[cfg(windows)]
    let (mut command, path) = {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut found = ["pwsh", "powershell"].into_iter();
        match found.find_map(|name| crate::programs::on_path(&path, name)) {
            Some(at) => (CommandBuilder::new(&at), at.to_string_lossy().into_owned()),
            None => {
                let command = CommandBuilder::new_default_prog();
                let path = command.get_shell();
                (command, path)
            }
        }
    };
    #[cfg(not(windows))]
    let (mut command, path) = {
        // As its first program, which reads what one at login does.
        let at_login = CommandBuilder::new_default_prog();
        let path = at_login.get_shell();
        let command = if cfg!(target_vendor = "apple") {
            at_login
        } else {
            CommandBuilder::new(&path)
        };
        (command, path)
    };
    let name = Path::new(&path)
        .file_stem()
        .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());

    command.cwd(folder);
    for of in NOT_OURS {
        command.env_remove(of);
    }
    for (of, says) in TELLS {
        command.env(of, says);
    }
    if name == "bash" {
        for (of, says) in BASH_TELLS {
            command.env(of, says);
        }
    }
    (command, name)
}

fn read(mut reader: Box<dyn Read + Send>, output: &Output) {
    let mut chunk = vec![0; READ];
    while let Ok(count @ 1..) = reader.read(&mut chunk) {
        output.put(&chunk[..count]);
    }
}

fn write(
    mut writer: Box<dyn Write + Send>,
    master: &Mutex<Box<dyn MasterPty + Send>>,
    told: &Receiver<Tell>,
) {
    for tell in told {
        match tell {
            Tell::Write(bytes) => {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    return;
                }
            }
            Tell::Resize(size) => {
                if let Err(error) = locked(master).resize(pty_size(size)) {
                    log::debug!("618code: a terminal is not resized: {error}");
                }
            }
        }
    }
}

/// Waits for the shell to end. What it left running has no terminal any
/// more, and ends too.
fn wait(mut child: Box<dyn Child + Send + Sync>, output: &Output) {
    #[cfg(unix)]
    let process = child.process_id();
    if let Err(error) = child.wait() {
        log::warn!("618code: a shell is not waited for: {error}");
    }
    #[cfg(unix)]
    if let Some(process) = process {
        sessions::end(process);
    }
    output.end();
}

#[cfg(all(test, unix))]
mod tests;
