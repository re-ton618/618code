//! One app a data folder. The first one started on it holds a lock there for
//! as long as its process lives; one started later asks the first to open
//! its window, and ends.
//!
//! What counts is the folder and not the app's id: a test's app runs beside
//! the user's own, each on a folder of its own, and neither reaches the
//! other.
//!
//! ```text
//! <data folder>/running/        only the user can go in
//!     lock                      held by the app that runs
//!     socket                    what it can be told over
//! ```
//!
//! # What is said over the socket
//!
//! JSON, a line each way: a [`Request`], then its answer. A connection may
//! ask more than once.
//!
//! ```text
//! > {"do":"open"}
//! < {"ok":true}
//! > {"do":"dance"}
//! < {"ok":false,"error":"unknown variant `dance`, expected `open`"}
//! ```
//!
//! An app that ends answers nothing, so who asks knows that nobody took it
//! in.
//!
//! Windows has the lock and no socket: there the tray's icon is the way back
//! to a window.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;

/// What the folder of the lock and the socket is called, and those.
const FOLDER: &str = "running";
const LOCK: &str = "lock";
#[cfg(unix)]
const SOCKET: &str = "socket";

/// How long one that is started waits for the one before it, which may be
/// about to end, and how often it looks.
const PATIENCE: Duration = Duration::from_secs(15);
const AGAIN: Duration = Duration::from_millis(100);
/// How long an answer may take.
#[cfg(unix)]
const ANSWERS: Duration = Duration::from_secs(5);

/// What the app that runs can be asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub(crate) enum Request {
    /// Its windows are to be there, and in front.
    Open,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Something the app was asked for. Dropped, it goes without an answer.
pub(crate) struct Call {
    pub(crate) request: Request,
    answer: oneshot::Sender<Answer>,
}

impl Call {
    /// It is done.
    pub(crate) fn done(self) {
        // Who asked may have left.
        let _ = self.answer.send(Answer {
            ok: true,
            error: None,
        });
    }
}

/// What the app hears of later ones.
pub(crate) type Calls = UnboundedReceiver<Call>;

/// Whose the data folder is.
pub(crate) enum Claim {
    /// This app's, until its process ends.
    Ours(Calls),
    /// That of one that runs, which opens its window.
    Theirs,
    /// That of one that runs and does not answer.
    Stuck,
}

/// The lock. It is let go by the system as the process ends and not before:
/// the last of what the app keeps is written after all of it is gone.
static HELD: OnceLock<File> = OnceLock::new();

/// Takes the data folder `data` for this process or, where another app has
/// it, has that one open its window. It waits for one that is about to end.
pub(crate) fn claim(data: &Path) -> Claim {
    let (claim, lock) = claim_within(data, PATIENCE);
    if let Some(lock) = lock {
        // A second app in one process would have found it locked.
        let _ = HELD.set(lock);
    }
    claim
}

fn claim_within(data: &Path, patience: Duration) -> (Claim, Option<File>) {
    let folder = data.join(FOLDER);
    let (tell, calls) = unbounded_channel();
    let lock = match open_lock(&folder) {
        Ok(lock) => lock,
        // Nothing can be kept there either. It is no reason not to start.
        Err(error) => {
            log::error!("618code: {} cannot be locked: {error}", folder.display());
            return (Claim::Ours(calls), None);
        }
    };
    let began = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => {
                if let Err(error) = listen(&folder, tell) {
                    log::error!("618code: a later start cannot reach this one: {error}");
                }
                return (Claim::Ours(calls), Some(lock));
            }
            Err(TryLockError::Error(error)) => {
                log::error!("618code: {} cannot be locked: {error}", folder.display());
                return (Claim::Ours(calls), None);
            }
            Err(TryLockError::WouldBlock) => {}
        }
        match ask(&folder, &Request::Open) {
            Ok(()) => return (Claim::Theirs, None),
            Err(error) => log::debug!("618code: the one that runs does not answer: {error}"),
        }
        if began.elapsed() >= patience {
            return (Claim::Stuck, None);
        }
        std::thread::sleep(AGAIN);
    }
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
fn make_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    const OWN: u32 = 0o700;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(OWN)
        .create(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(OWN))
}

#[cfg(not(unix))]
fn make_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

/// Hears what is asked over the socket until the process ends. Only who
/// holds the lock may call it: it takes the place of one that was left.
#[cfg(unix)]
fn listen(folder: &Path, tell: UnboundedSender<Call>) -> io::Result<()> {
    let at = folder.join(SOCKET);
    match fs::remove_file(&at) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = std::os::unix::net::UnixListener::bind(&at)?;
    std::thread::Builder::new()
        .name("instance".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // Out of files, say: not again at once.
                    std::thread::sleep(AGAIN);
                    continue;
                };
                let tell = tell.clone();
                let heard = std::thread::Builder::new().spawn(move || {
                    if let Err(error) = hear(&stream, &tell) {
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
fn hear(stream: &std::os::unix::net::UnixStream, tell: &UnboundedSender<Call>) -> io::Result<()> {
    use std::io::{BufRead, BufReader};
    for line in BufReader::new(stream).lines() {
        let answer = match serde_json::from_str(&line?) {
            Ok(request) => {
                let (answer, answered) = oneshot::channel();
                if tell.send(Call { request, answer }).is_err() {
                    return Ok(());
                }
                match answered.blocking_recv() {
                    Ok(answer) => answer,
                    Err(_) => return Ok(()),
                }
            }
            Err(error) => Answer {
                ok: false,
                error: Some(error.to_string()),
            },
        };
        say(stream, &answer)?;
    }
    Ok(())
}

/// Asks the app that has the folder, and waits until it did that.
#[cfg(unix)]
fn ask(folder: &Path, request: &Request) -> io::Result<()> {
    use std::io::{BufRead, BufReader};
    let stream = std::os::unix::net::UnixStream::connect(folder.join(SOCKET))?;
    stream.set_read_timeout(Some(ANSWERS))?;
    say(&stream, request)?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let answer: Answer = serde_json::from_str(&line)?;
    match answer.error {
        _ if answer.ok => Ok(()),
        error => Err(io::Error::other(error.unwrap_or_default())),
    }
}

#[cfg(not(unix))]
fn ask(_: &Path, _: &Request) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Writes `what` as a line of its own.
#[cfg(unix)]
fn say(mut stream: &std::os::unix::net::UnixStream, what: &impl Serialize) -> io::Result<()> {
    use std::io::Write;
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    stream.write_all(&line)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;

    use super::*;
    use crate::testing::Folder;

    const SHORT: Duration = Duration::from_millis(300);

    /// The app that has the folder, for as long as the lock is there.
    fn first(data: &Path) -> (Calls, File) {
        match claim_within(data, SHORT) {
            (Claim::Ours(calls), Some(lock)) => (calls, lock),
            _ => panic!("nobody else has it"),
        }
    }

    #[test]
    fn a_later_start_has_the_first_one_open_and_another_folder_is_another_app() {
        let [data, other] = ["instance", "instance-other"].map(|name| Folder::new(name, &[]));
        let (mut calls, _lock) = first(&data);
        let (mut others, _other_lock) = first(&other);
        let later = std::thread::spawn({
            let data = data.to_path_buf();
            move || claim_within(&data, PATIENCE)
        });
        let call = calls.blocking_recv().unwrap();
        assert_eq!(call.request, Request::Open);
        call.done();
        assert!(matches!(later.join().unwrap(), (Claim::Theirs, None)));
        assert!(others.try_recv().is_err());

        let mode = data.join(FOLDER).metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn a_later_start_takes_over_from_one_that_ends_and_not_from_one_that_hangs() {
        let data = Folder::new("instance-ends", &[]);
        let (calls, lock) = first(&data);
        // It takes nothing in any more, and has the folder yet.
        drop(calls);
        assert!(matches!(claim_within(&data, SHORT), (Claim::Stuck, None)));
        let ends = std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            drop(lock);
        });
        let (mut calls, _lock) = match claim_within(&data, PATIENCE) {
            (Claim::Ours(calls), Some(lock)) => (calls, lock),
            _ => panic!("the first one ended"),
        };
        ends.join().unwrap();

        // The socket is its own from now on.
        let folder = data.join(FOLDER);
        let asks = std::thread::spawn(move || ask(&folder, &Request::Open));
        calls.blocking_recv().unwrap().done();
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
        calls.blocking_recv().unwrap().done();
        assert_eq!(answers.next().unwrap().unwrap(), r#"{"ok":true}"#);
    }
}
