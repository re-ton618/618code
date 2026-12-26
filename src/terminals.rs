//! The user's shell in pseudo-terminals. The shell of each leads a session
//! of its own, and everything that is started in it is of that session: it
//! all ends with the terminal or with the app ([`sessions`]). Of a shell that
//! exits by itself what outlives it stays, as with any terminal.
//!
//! A shell has threads of its own that read it, write to it and wait for its
//! end: nothing here holds up the UI. What it writes waits in its [`Output`]
//! until the store takes it, and while that is full so does the program, as
//! one does that writes to a slow terminal. What a screen makes of it is in
//! [`screen`].

mod powershell;
mod rewrap;
pub(crate) mod screen;
mod sessions;

use std::error::Error;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use nsh_base::TerminalSize;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// What a shell may have written that nobody took yet, in bytes: more than
/// is taken in a frame, so that a fast program is held up by no more than
/// the screen.
const MOST_WAITING: usize = 256 * 1024;
/// What is read at once. A pseudo-terminal of Linux gives no more than 4 KB.
const READ: usize = 16 * 1024;
/// How long the last words of a shell that ended may take to be read: what it
/// left running may keep its terminal open for ever.
const LAST_WORDS: Duration = Duration::from_millis(100);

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
/// stays, and is told the same status; where they set it anew, failures are
/// not told. The status is given back as part of a list, which springs no
/// trap for errors, and nothing of it is printed under `set -x`.
const BASH_TELLS: [(&str, &str); 2] = [
    ("PS0", "\x1b]133;C\x07"),
    (
        "PROMPT_COMMAND",
        r#"{ _ended=$?; printf '\e]133;D;%s\a' "$_ended"; (exit "$_ended") && :; } 2>/dev/null"#,
    ),
];
/// Zsh says so with the mark it puts before a prompt whose line is not empty,
/// and covers where it is: with the status in front of its own. Nothing tells
/// that a command begins.
const ZSH_TELLS: [(&str, &str); 1] = [("PROMPT_EOL_MARK", "%{\x1b]133;D;%?\x07%}%B%S%#%s%b")];
/// Has a bash take the place of this one that reads [`BASH_READY`] for the
/// user's file, with no file on the disk.
const BASH_STARTS: &str = r#"exec "$0" --rcfile <(printf %s "$1") -i"#;
/// Reads the user's file, has [`BASH_TELLS`] back where that set them anew, and
/// tells that it is done.
const BASH_READY: &str = r#"eval "exec ${BASH_SOURCE##*/}<&-"
_618_tells=$PROMPT_COMMAND
if [ -r ~/.bashrc ]; then . ~/.bashrc; fi
[[ $PS0 == *'133;C'* ]] || PS0=$'\e]133;C\a'$PS0
[[ "${PROMPT_COMMAND[*]}" == *'133;D'* ]] ||
  PROMPT_COMMAND="$_618_tells${PROMPT_COMMAND:+; $PROMPT_COMMAND}"
unset _618_tells
printf '\e]133;A\a'
"#;
/// The same for fish, whose earlier versions do not tell of commands either. It
/// has the mark of a prompt before a question in its files, too, so this one is
/// as if a first command had ended.
const FISH_READY: &str = r"function __618_began --on-event fish_preexec
    printf '\e]133;C\a'
end
function __618_ended --on-event fish_postexec
    printf '\e]133;D;%s\a' $status
end
printf '\e]133;D;0\a'";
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
    /// writes, and at last that it is gone, goes to `output`. One that is to
    /// `run` a command tells when its files are done, where it can.
    fn start(
        &self,
        folder: &str,
        size: TerminalSize,
        output: Arc<Output>,
        run: bool,
    ) -> Result<Arc<dyn Shell>, String>;
}

/// A shell that was started.
pub(crate) trait Shell: Send + Sync {
    /// What the shell is called: "bash".
    fn name(&self) -> &str;

    /// Gives the program these bytes, as if they were typed.
    fn write(&self, bytes: Vec<u8>);

    fn resize(&self, size: TerminalSize);

    /// What has the terminal now. It asks the system, which takes long to say
    /// what runs behind the shell, unless that is what ran there the last
    /// time: none where the shell has it and that was not to be looked for.
    fn foreground(&self, behind: bool) -> Option<Foreground>;

    /// The jobs of the shell, by the numbers the system has for them, with or
    /// without the one that has the terminal. It asks the system, too.
    fn jobs(&self, in_front: bool) -> Vec<u32>;

    /// Those of these jobs that are there yet. That takes long only as one of
    /// them is gone.
    fn left_of(&self, jobs: &[u32]) -> Vec<u32>;

    /// Ends the shell and all that was started in it, and waits for that.
    fn end(&self);
}

/// What has a terminal. A program is told of by its command line, where the
/// system has it; on Windows only the shell tells that there is one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum Foreground {
    /// The shell, which waits for a command, as far as is known.
    #[default]
    Shell,
    /// The shell too, while this runs behind it.
    Behind(Option<String>),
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
    /// The shell is gone, with this code.
    gone: Option<i32>,
}

/// What is taken of an [`Output`] at once.
pub(crate) struct Taken {
    pub(crate) bytes: Vec<u8>,
    /// There is more.
    pub(crate) more: bool,
    /// The shell is gone, with this code.
    pub(crate) gone: Option<i32>,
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

    /// The shell is gone, with this code.
    pub(crate) fn end(&self, code: i32) {
        locked(&self.waiting).gone = Some(code);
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
        run: bool,
    ) -> Result<Arc<dyn Shell>, String> {
        if !Path::new(folder).is_dir() {
            return Err(format!("{folder} is not there."));
        }
        Started::new(shell(folder, run), size, output)
            .map(|shell| Arc::new(shell) as Arc<dyn Shell>)
            .map_err(|error| format!("No terminal can be opened: {error}"))
    }
}

/// What a shell is told to do, in its order.
enum Tell {
    Write(Vec<u8>),
    Resize(TerminalSize),
}

/// The app's end of a terminal; none once that is closed, as Windows ends one.
type Master = Mutex<Option<Box<dyn MasterPty + Send>>>;

struct Started {
    name: String,
    /// The process of the shell, which its session is named by.
    #[cfg(unix)]
    process: Option<u32>,
    #[cfg(unix)]
    jobs: Mutex<sessions::Jobs>,
    #[cfg(not(unix))]
    killer: Mutex<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    master: Arc<Master>,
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

        let master = Arc::new(Mutex::new(Some(pair.master)));
        let (tells, told) = channel();
        let for_writer = master.clone();
        thread::spawn(move || write(writer, &for_writer, &told));
        let for_reader = output.clone();
        let (reads, all_read) = sync_channel::<()>(0);
        thread::spawn(move || {
            read(reader, &for_reader);
            drop(reads);
        });
        thread::spawn(move || {
            let code = wait(child);
            // It says nothing, and is dropped as all was read.
            let _ = all_read.recv_timeout(LAST_WORDS);
            output.end(code);
        });
        Ok(Self {
            name,
            #[cfg(unix)]
            process,
            #[cfg(unix)]
            jobs: Mutex::default(),
            #[cfg(not(unix))]
            killer,
            master,
            tells: Mutex::new(tells),
        })
    }

    #[cfg(unix)]
    fn leader_in_front(&self) -> Option<i32> {
        locked(&self.master).as_ref()?.process_group_leader()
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
    fn foreground(&self, behind: bool) -> Option<Foreground> {
        let leader = self.leader_in_front();
        let leader = leader.and_then(|leader| u32::try_from(leader).ok());
        match leader {
            Some(leader) if Some(leader) != self.process => {
                Some(Foreground::Program(sessions::command_line(leader)))
            }
            _ if !behind => None,
            _ => Some(
                match self
                    .process
                    .and_then(|shell| locked(&self.jobs).behind(shell))
                {
                    Some(line) => Foreground::Behind(line),
                    None => Foreground::Shell,
                },
            ),
        }
    }

    #[cfg(unix)]
    fn jobs(&self, in_front: bool) -> Vec<u32> {
        let all = |shell| locked(&self.jobs).all(shell);
        let mut jobs = self.process.map(all).unwrap_or_default();
        if !in_front {
            let front = self.leader_in_front();
            jobs.retain(|&job| i32::try_from(job).ok() != front);
        }
        jobs
    }

    #[cfg(unix)]
    fn left_of(&self, jobs: &[u32]) -> Vec<u32> {
        let left = |shell| locked(&self.jobs).left_of(jobs, shell);
        self.process.map(left).unwrap_or_default()
    }

    #[cfg(not(unix))]
    fn jobs(&self, _: bool) -> Vec<u32> {
        Vec::new()
    }

    #[cfg(not(unix))]
    fn left_of(&self, _: &[u32]) -> Vec<u32> {
        Vec::new()
    }

    /// Windows does not tell: only the shell may, by its marks.
    #[cfg(not(unix))]
    fn foreground(&self, _: bool) -> Option<Foreground> {
        Some(Foreground::Shell)
    }

    #[cfg(unix)]
    fn end(&self) {
        if let Some(process) = self.process {
            sessions::end(process);
        }
    }

    /// What is in a console ends with that. It waits for it.
    #[cfg(not(unix))]
    fn end(&self) {
        drop(locked(&self.master).take());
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
/// do, and what it is called. One that is to `run` a command tells when its
/// files are done.
fn shell(folder: &str, run: bool) -> (CommandBuilder, String) {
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
    // One of Windows always does: what runs in it nobody else tells.
    if (run || cfg!(windows))
        && let Some(args) = tells_when_ready(&name, &path)
    {
        command = CommandBuilder::new(&path);
        command.args(args);
    }

    command.cwd(folder);
    for of in NOT_OURS {
        command.env_remove(of);
    }
    for (of, says) in TELLS {
        command.env(of, says);
    }
    // Whatever it is: the files of one may put another in its place.
    for (of, says) in BASH_TELLS.iter().chain(&ZSH_TELLS) {
        command.env(of, says);
    }
    (command, name)
}

/// Whether a shell of this name tells of its prompts.
pub(crate) fn tells_of_prompts(name: &str) -> bool {
    matches!(name, "bash" | "zsh" | "fish" | "pwsh" | "powershell")
}

/// What a shell is started with to tell when its files are done: before that,
/// what it shows may be a question of theirs. Zsh has no way for it, but prompts for nothing else with its mark.
fn tells_when_ready(name: &str, path: &str) -> Option<Vec<String>> {
    let args: Vec<&str> = match name {
        // One at login reads other files, and takes none by a name.
        "bash" if !cfg!(target_vendor = "apple") => {
            // With `-p` it does not read the user's file for scripts.
            vec![
                "--norc",
                "--noprofile",
                "-p",
                "-c",
                BASH_STARTS,
                path,
                BASH_READY,
            ]
        }
        "fish" if cfg!(target_vendor = "apple") => vec!["-l", "-C", FISH_READY],
        "fish" => vec!["-C", FISH_READY],
        "pwsh" | "powershell" => vec!["-NoLogo", "-NoExit", "-Command", powershell::READY],
        _ => return None,
    };
    Some(args.into_iter().map(str::to_owned).collect())
}

fn read(mut reader: Box<dyn Read + Send>, output: &Output) {
    let mut chunk = vec![0; READ];
    while let Ok(count @ 1..) = reader.read(&mut chunk) {
        output.put(&chunk[..count]);
    }
}

fn write(mut writer: Box<dyn Write + Send>, master: &Master, told: &Receiver<Tell>) {
    for tell in told {
        match tell {
            Tell::Write(bytes) => {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    return;
                }
            }
            Tell::Resize(size) => {
                if let Some(master) = &*locked(master)
                    && let Err(error) = master.resize(pty_size(size))
                {
                    log::debug!("618code: a terminal is not resized: {error}");
                }
            }
        }
    }
}

/// Waits for the shell to end, and tells with what code.
fn wait(mut child: Box<dyn Child + Send + Sync>) -> i32 {
    match child.wait() {
        Ok(status) => i32::try_from(status.exit_code()).unwrap_or(1),
        Err(error) => {
            log::warn!("618code: a shell is not waited for: {error}");
            0
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
