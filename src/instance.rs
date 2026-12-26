//! One app a data folder. The first one started on it holds a lock there for
//! as long as its process lives; one started later asks the first to open
//! its window, and ends. The `618code` command asks it for more
//! ([`crate::cli`]).
//!
//! What counts is the folder and not the app's id: a test's app runs beside
//! the user's own, each on a folder of its own, and neither reaches the
//! other.
//!
//! ```text
//! <data folder>/running/        only the user can go in
//!     lock                      held by the app that runs, with its pid
//!     socket                    what it can be told over
//! ```
//!
//! # What is said over the socket
//!
//! JSON, a line each way: a [`Request`], then its answer ([`said`]). A
//! connection may ask more than once.
//!
//! ```text
//! > {"do":"open"}
//! < {"ok":true}
//! > {"do":"dance"}
//! < {"ok":false,"error":"unknown variant `dance`, expected one of ..."}
//! ```
//!
//! A line has a megabyte at the most. An app that ends answers nothing, so
//! who asks knows that nobody took it in. One that hangs answers nothing
//! either: the user is asked whether to end it ([`end`]). What was asked by
//! one that left since is not done: they were told that it was not.
//!
//! Windows has the lock and no socket, so nothing here can ask or be asked: a
//! later start is NSH's to see to (`singleInstance` in `nsh.json`), which has the
//! first open its window before this is come to.

mod asker;
#[cfg(unix)]
pub(crate) mod client;
pub(crate) mod said;

use std::fs::{self, File, TryLockError};
#[cfg(unix)]
use std::io::BufRead;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde::Serialize;
#[cfg(unix)]
use serde::de::IgnoredAny;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub(crate) use asker::{Asker, mark, signed};
use said::{Answer, Refusal, Request};

/// What the folder of the lock and the socket is called, and those.
const FOLDER: &str = "running";
const LOCK: &str = "lock";
#[cfg(unix)]
const SOCKET: &str = "socket";

/// How long one that is started waits for the one before it, which may be
/// about to end, and how often it looks.
const PATIENCE: Duration = Duration::from_secs(15);
const AGAIN: Duration = Duration::from_millis(100);
/// How long one that was told to end has to do so by itself, and then how
/// long the system may take to end it.
#[cfg(unix)]
const LEAVES: Duration = Duration::from_secs(3);
#[cfg(unix)]
const ENDS: Duration = Duration::from_secs(5);
/// The longest line that is read, in bytes.
#[cfg(unix)]
const LONGEST: u64 = 1024 * 1024;
/// How long an answer may take.
#[cfg(unix)]
const ANSWERS: Duration = Duration::from_secs(5);
/// How often it is looked whether who waits for an answer is still there.
#[cfg(unix)]
const LOOKS: Duration = Duration::from_secs(1);

/// Something the app was asked for. Dropped, it goes without an answer.
pub(crate) struct Call {
    pub(crate) request: Request,
    pub(crate) from: Asker,
    answer: Sender<Answer>,
    has_left: Box<dyn Fn() -> bool + Send>,
}

impl Call {
    /// One of the tests' own, and what it is answered.
    #[cfg(test)]
    pub(crate) fn new(
        request: Request,
        from: Asker,
        has_left: impl Fn() -> bool + Send + 'static,
    ) -> (Self, std::sync::mpsc::Receiver<Answer>) {
        let (answer, answered) = std::sync::mpsc::channel();
        let call = Self {
            request,
            from,
            answer,
            has_left: Box::new(has_left),
        };
        (call, answered)
    }

    /// Whether who asked is gone, and hears no answer any more.
    pub(crate) fn has_left(&self) -> bool {
        (self.has_left)()
    }

    /// What came of it.
    pub(crate) fn answer(self, told: Result<impl Serialize, Refusal>) {
        let answer = match told {
            Ok(told) => Answer::told(&told),
            Err(refusal) => refusal.into(),
        };
        // They may have left just now.
        let _ = self.answer.send(answer);
    }
}

/// What the app hears of later ones.
pub(crate) type Calls = UnboundedReceiver<Call>;

/// The data folder is this app's, until its process ends.
pub(crate) struct Ours {
    pub(crate) calls: Calls,
    /// A later start can have it open its window. Else that would find no
    /// app, or one it cannot talk to.
    pub(crate) reached: bool,
}

impl Ours {
    /// It could not be made sure of. That is no reason not to start: nothing
    /// can be kept there either.
    pub(crate) fn unreached() -> Self {
        let (_, calls) = unbounded_channel();
        Self {
            calls,
            reached: false,
        }
    }
}

/// Whose the data folder is.
pub(crate) enum Claim {
    Ours(Ours),
    /// That of one that runs, which opens its window.
    #[cfg(unix)]
    Theirs,
    /// That of one that runs and does not answer.
    Stuck,
}

/// The lock. It is let go by the system as the process ends and not before:
/// the last of what the app keeps is written after all of it is gone.
static HELD: OnceLock<File> = OnceLock::new();
/// The data folder that is this process's.
static OURS: OnceLock<PathBuf> = OnceLock::new();

/// Takes the data folder `data` for this process or, where another app has
/// it, has that one open its window. It waits for one that is about to end.
pub(crate) fn claim(data: &Path) -> Claim {
    keep(data, claim_within(data, PATIENCE, true))
}

/// Ends the app that has the data folder and hangs, and takes it. It waits
/// for that.
pub(crate) fn end(data: &Path) -> Claim {
    keep(data, end_first(data))
}

fn keep(data: &Path, (claim, lock): (Claim, Option<File>)) -> Claim {
    if let Some(lock) = lock {
        // A second app in one process would have found it locked.
        let _ = HELD.set(lock);
        let _ = OURS.set(data.to_owned());
    }
    claim
}

/// Tries for as long as `patience` and, where it `asks`, has the one that
/// has the folder open its window.
fn claim_within(data: &Path, patience: Duration, asks: bool) -> (Claim, Option<File>) {
    // All that is kept, wherever in it, is the user's alone.
    if let Err(error) = make_private(data) {
        log::warn!("618code: others may read {}: {error}", data.display());
    }
    let folder = data.join(FOLDER);
    let lock = match open_lock(&folder) {
        Ok(lock) => lock,
        Err(error) => {
            log::error!("618code: {} cannot be locked: {error}", folder.display());
            return (Claim::Ours(Ours::unreached()), None);
        }
    };
    let began = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => {
                let (tell, calls) = unbounded_channel();
                let listens = sign(&lock).and_then(|()| listen(data, tell));
                if let Err(error) = &listens {
                    log::error!("618code: a later start cannot reach this one: {error}");
                }
                let reached = listens.is_ok();
                return (Claim::Ours(Ours { calls, reached }), Some(lock));
            }
            Err(TryLockError::Error(error)) => {
                log::error!("618code: {} cannot be locked: {error}", folder.display());
                return (Claim::Ours(Ours::unreached()), None);
            }
            Err(TryLockError::WouldBlock) => {}
        }
        #[cfg(not(unix))]
        let _ = asks;
        #[cfg(unix)]
        if asks {
            match client::ask(data, &Request::Open { thread: None }) {
                Ok(IgnoredAny) => return (Claim::Theirs, None),
                Err(why) => log::debug!("618code: the one that runs does not answer: {why:?}"),
            }
        }
        if began.elapsed() >= patience {
            return (Claim::Stuck, None);
        }
        std::thread::sleep(AGAIN);
    }
}

/// Writes in the lock whose it is.
fn sign(mut lock: &File) -> io::Result<()> {
    lock.set_len(0)?;
    write!(lock, "{}", std::process::id())
}

/// It is told to end, which has it save what it can, and is ended where it
/// does not hear that.
#[cfg(unix)]
fn end_first(data: &Path) -> (Claim, Option<File>) {
    use rustix::process::{Pid, Signal, kill_process};
    for (signal, patience) in [(Signal::TERM, LEAVES), (Signal::KILL, ENDS)] {
        // Read anew: another may have the folder by now.
        let pid = fs::read_to_string(data.join(FOLDER).join(LOCK))
            .ok()
            .and_then(|pid| Pid::from_raw(pid.parse().ok()?));
        let Some(pid) = pid.filter(|pid| pid.as_raw_nonzero().get() > 1) else {
            log::error!("618code: nothing tells which process has the data folder");
            break;
        };
        if let Err(error) = kill_process(pid, signal) {
            log::warn!("618code: the one that runs cannot be ended: {error}");
        }
        let taken = claim_within(data, patience, false);
        if !matches!(taken.0, Claim::Stuck) {
            return taken;
        }
    }
    (Claim::Stuck, None)
}

#[cfg(not(unix))]
fn end_first(_: &Path) -> (Claim, Option<File>) {
    (Claim::Stuck, None)
}

fn open_lock(folder: &Path) -> io::Result<File> {
    make_private(folder)?;
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(LOCK))
}

/// Makes the folder one that only the user can go in: who cannot, cannot
/// reach the socket either, whatever the system makes of that one's own
/// rights.
#[cfg(unix)]
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    const OWN: u32 = 0o700;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(OWN)
        .create(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(OWN))
}

#[cfg(not(unix))]
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

/// Hears what is asked over the socket until the process ends. Only who
/// holds the lock may call it: it takes the place of one that was left.
#[cfg(unix)]
fn listen(data: &Path, tell: UnboundedSender<Call>) -> io::Result<()> {
    let at = data.join(FOLDER).join(SOCKET);
    match fs::remove_file(&at) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = std::os::unix::net::UnixListener::bind(&at)?;
    let data = data.to_owned();
    std::thread::Builder::new()
        .name("instance".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // Out of files, say: not again at once.
                    std::thread::sleep(AGAIN);
                    continue;
                };
                let (tell, data) = (tell.clone(), data.clone());
                let heard = std::thread::Builder::new().spawn(move || {
                    if let Err(error) = hear(&stream, &data, &tell) {
                        log::debug!("618code: who asked is gone: {error}");
                    }
                });
                if let Err(error) = heard {
                    log::warn!("618code: a request is passed over: {error}");
                }
            }
        })?;
    Ok(())
}

#[cfg(not(unix))]
fn listen(_: &Path, _: UnboundedSender<Call>) -> io::Result<()> {
    Ok(())
}

/// Takes in what one connection asks, a line at a time, until it is over or
/// the app does not answer any more.
#[cfg(unix)]
fn hear(
    stream: &std::os::unix::net::UnixStream,
    data: &Path,
    tell: &UnboundedSender<Call>,
) -> io::Result<()> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    stream.set_write_timeout(Some(ANSWERS))?;
    let mut lines = io::BufReader::new(stream);
    loop {
        let line = match read_line(&mut lines) {
            // Where the next one begins nobody knows.
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                return say(stream, &Answer::refused(&error));
            }
            line => line?,
        };
        if line.is_empty() {
            return Ok(());
        }
        let answer = match serde_json::from_str(&line) {
            Ok(request) => {
                let (answer, answered) = channel();
                let asker = stream.try_clone()?;
                let call = Call {
                    request,
                    from: asker::who(stream, data),
                    answer,
                    has_left: Box::new(move || has_left(&asker)),
                };
                if tell.send(call).is_err() {
                    return Ok(());
                }
                loop {
                    match answered.recv_timeout(LOOKS) {
                        Ok(answer) => break answer,
                        Err(RecvTimeoutError::Timeout) if !has_left(stream) => {}
                        Err(_) => return Ok(()),
                    }
                }
            }
            Err(error) => Answer::refused(&error),
        };
        say(stream, &answer)?;
    }
}

/// Whether nobody is at the other end any more. One that only has nothing
/// more to ask is.
#[cfg(unix)]
fn has_left(stream: &std::os::unix::net::UnixStream) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut ends = [PollFd::new(stream, PollFlags::empty())];
    let now = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    poll(&mut ends, Some(&now)).is_ok() && ends[0].revents().contains(PollFlags::HUP)
}

/// The next line, with its end; empty as there is none.
#[cfg(unix)]
fn read_line(from: &mut impl BufRead) -> io::Result<String> {
    use std::io::Read;
    let mut line = String::new();
    let read = from.take(LONGEST).read_line(&mut line)?;
    if read as u64 == LONGEST && !line.ends_with('\n') {
        let why = "the line is too long";
        return Err(io::Error::new(io::ErrorKind::InvalidData, why));
    }
    Ok(line)
}

/// Writes the answer as a line of its own.
#[cfg(unix)]
fn say(stream: &std::os::unix::net::UnixStream, answer: &Answer) -> io::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    if line.len() as u64 >= LONGEST {
        line = serde_json::to_vec(&Answer::refused(&"There is too much to tell."))?;
    }
    write_line(stream, line)
}

#[cfg(unix)]
fn write_line(mut stream: &std::os::unix::net::UnixStream, mut line: Vec<u8>) -> io::Result<()> {
    line.push(b'\n');
    stream.write_all(&line)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::BufReader;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;

    use super::*;
    use crate::testing::Folder;

    const SHORT: Duration = Duration::from_millis(300);
    const OPEN: Request = Request::Open { thread: None };

    /// The app that has the folder, for as long as the lock is there.
    fn first(data: &Path) -> (Calls, File) {
        ours(claim_within(data, SHORT, true))
    }

    fn ours(claimed: (Claim, Option<File>)) -> (Calls, File) {
        match claimed {
            (Claim::Ours(Ours { calls, reached }), Some(lock)) => {
                assert!(reached);
                (calls, lock)
            }
            _ => panic!("nobody else has it"),
        }
    }

    #[test]
    fn a_later_start_has_the_first_one_open_and_another_folder_is_another_app() {
        let [data, other] = ["instance", "instance-other"].map(|name| Folder::new(name, &[]));
        fs::create_dir(&*data).unwrap();
        fs::set_permissions(&*data, fs::Permissions::from_mode(0o755)).unwrap();
        let (mut calls, _lock) = first(&data);
        let (mut others, _other_lock) = first(&other);
        let later = std::thread::spawn({
            let data = data.to_path_buf();
            move || claim_within(&data, PATIENCE, true)
        });
        let call = calls.blocking_recv().unwrap();
        assert_eq!(call.request, OPEN);
        call.answer(Ok(()));
        assert!(matches!(later.join().unwrap(), (Claim::Theirs, None)));
        assert!(others.try_recv().is_err());

        // Nobody else sees what is kept, also where the folder was there.
        for folder in [&*data, &data.join(FOLDER)] {
            let mode = folder.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{folder:?}");
        }
    }

    #[test]
    fn a_later_start_takes_over_from_one_that_ends_and_not_from_one_that_hangs() {
        let data = Folder::new("instance-ends", &[]);
        let (calls, lock) = first(&data);
        // It takes nothing in any more, and has the folder yet.
        drop(calls);
        let again = claim_within(&data, SHORT, true);
        assert!(matches!(again, (Claim::Stuck, None)));
        let ends = std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            drop(lock);
        });
        let (mut calls, _lock) = ours(claim_within(&data, PATIENCE, true));
        ends.join().unwrap();

        // The socket is its own from now on.
        let at = data.to_path_buf();
        let asks = std::thread::spawn(move || client::ask::<()>(&at, &OPEN));
        calls.blocking_recv().unwrap().answer(Ok(()));
        asks.join().unwrap().unwrap();
    }

    #[test]
    fn what_is_not_known_is_refused_and_the_connection_goes_on() {
        let data = Folder::new("instance-asks", &[]);
        let (mut calls, _lock) = first(&data);
        let mut stream = UnixStream::connect(data.join(FOLDER).join(SOCKET)).unwrap();
        stream.write_all(b"{\"do\":\"dance\"}\n").unwrap();
        let mut answers = BufReader::new(stream.try_clone().unwrap()).lines();
        let refused = answers.next().unwrap().unwrap();
        assert!(refused.starts_with(r#"{"ok":false,"error":"#), "{refused}");
        stream.write_all(b"{\"do\":\"open\"}\n").unwrap();
        calls.blocking_recv().unwrap().answer(Ok(()));
        assert_eq!(answers.next().unwrap().unwrap(), r#"{"ok":true}"#);
    }

    #[test]
    fn a_line_without_an_end_is_refused_before_it_is_all_there() {
        let mut endless = io::BufReader::new(io::repeat(b'a'));
        let refused = read_line(&mut endless).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        let mut last = io::BufReader::new(&b"one\ntwo"[..]);
        let lines = [(); 3].map(|()| read_line(&mut last).unwrap());
        assert_eq!(lines, ["one\n", "two", ""]);
    }

    #[test]
    fn one_that_cannot_be_reached_knows() {
        let data = Folder::new("instance-deep", &[]);
        // No socket has a path as long as this.
        let deep = data.join("d".repeat(120));
        let (claim, lock) = claim_within(&deep, SHORT, true);
        assert!(matches!(claim, Claim::Ours(Ours { reached: false, .. })));
        assert!(lock.is_some());
    }

    #[test]
    fn one_that_hangs_is_ended_by_the_pid_in_its_lock() {
        let data = Folder::new("instance-hangs", &[]);
        let (calls, lock) = first(&data);
        drop(calls);
        // This process has the lock for one that does not hear that it is
        // to end.
        let deaf = "trap '' TERM; echo; while :; do sleep 0.1; done";
        let mut hangs = std::process::Command::new("sh")
            .args(["-c", deaf])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        let mut out = BufReader::new(hangs.stdout.take().unwrap());
        out.read_line(&mut said).unwrap();
        lock.set_len(0).unwrap();
        fs::write(data.join(FOLDER).join(LOCK), hangs.id().to_string()).unwrap();
        let ends = std::thread::spawn(move || {
            let ended = hangs.wait().unwrap();
            drop(lock);
            ended
        });
        ours(end_first(&data));
        assert!(!ends.join().unwrap().success());
        let pid = fs::read_to_string(data.join(FOLDER).join(LOCK)).unwrap();
        assert_eq!(pid, std::process::id().to_string());
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn a_later_start_takes_over_from_one_that_ends_and_not_from_one_that_runs() {
        const SHORT: Duration = Duration::from_millis(300);
        let data = Folder::new("instance", &[]);
        let (first, lock) = claim_within(&data, SHORT, true);
        assert!(matches!(first, Claim::Ours(Ours { reached: true, .. })));
        assert!(matches!(claim_within(&data, SHORT, true).0, Claim::Stuck));
        drop(lock);
        assert!(matches!(
            claim_within(&data, SHORT, true),
            (Claim::Ours(_), Some(_))
        ));
    }
}
