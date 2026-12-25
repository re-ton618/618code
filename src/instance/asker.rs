//! Who asks over the socket: whether it is an agent of this app, from the
//! shell it runs commands in, and in which thread.
//!
//! An agent's process has a mark in its environment ([`mark`]), and all it
//! starts gets that too. The system tells which process is at the other end,
//! and that one or one that started it has the mark. So what an agent asks in
//! the usual ways is known for its own, whatever the client says. Where the
//! process at the other end is gone, nobody can tell ([`Asker::Unknown`]).
//!
//! It is no wall: what runs as the user can take the mark off and leave its
//! parents, as it can type in the user's own terminal. Two ways that an agent
//! may take by habit do both, and it is taken for the user there: a command
//! typed into a tmux server that ran before, and `systemd-run --user` without
//! `--scope`. The shells of a tmux server that an agent started are taken for
//! the agent's, whoever types in them.

#[cfg(target_os = "linux")]
use std::io;

use nsh_core::prelude::SharedString;

use crate::agent::ThreadId;

/// The variable with the mark: the thread, the process of the app, and the
/// folder of its data. The numbers of threads are of that folder.
const MARK: &str = "CODE618_THREAD";

/// Who asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    User,
    /// The agent of this thread.
    Agent(ThreadId),
    /// The process that asked is gone, and what it was with it: another has
    /// the connection from it.
    Unknown,
}

/// What the process of a thread's agent has in its environment.
pub(crate) fn mark(thread: ThreadId) -> Vec<(String, String)> {
    let Some(data) = super::OURS.get() else {
        return Vec::new();
    };
    let mark = written(thread, std::process::id(), &data.to_string_lossy());
    vec![(MARK.to_owned(), mark)]
}

fn written(thread: ThreadId, process: u32, data: &str) -> String {
    format!("{}:{process}:{data}", thread.0)
}

/// The thread that `mark` is of, where that is one of `data`.
#[cfg(any(test, target_os = "linux"))]
fn read(mark: &str, data: &str) -> Option<ThreadId> {
    let (thread, rest) = mark.split_once(':')?;
    let (_, of) = rest.split_once(':')?;
    (of == data).then_some(ThreadId(thread.parse().ok()?))
}

/// Who is at the other end of `stream`.
#[cfg(target_os = "linux")]
pub(super) fn who(stream: &std::os::unix::net::UnixStream, data: &std::path::Path) -> Asker {
    let Ok(peer) = rustix::net::sockopt::socket_peercred(stream) else {
        return Asker::Unknown;
    };
    let own = std::env::var(MARK).ok();
    above(
        peer.pid.as_raw_nonzero().get(),
        &data.to_string_lossy(),
        own.as_deref(),
    )
}

/// Only Linux tells what is in the environment of another process.
#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn who(_: &std::os::unix::net::UnixStream, _: &std::path::Path) -> Asker {
    Asker::User
}

/// Whose `process` is: it goes by the first one with a mark, from there up to
/// this app. `own` is the mark the app was itself started with, by an agent:
/// its terminals have that too, and they are the user's.
#[cfg(target_os = "linux")]
fn above(process: i32, data: &str, own: Option<&str>) -> Asker {
    /// More than anyone has, and than end while they are gone through.
    const DEEP: usize = 100;
    let mut at = process;
    for _ in 0..DEEP {
        if at <= 1 || at.unsigned_abs() == std::process::id() {
            return Asker::User;
        }
        // That of another user, such as who logged this one in, is not told.
        let environment = std::fs::read(format!("/proc/{at}/environ")).unwrap_or_default();
        // It is told after that whether the process was still there for it.
        at = match parent(at) {
            Ok(_) if let Some(thread) = marked(&environment, data, own) => {
                return Asker::Agent(thread);
            }
            Ok(parent) => parent,
            Err(_) if at == process => return Asker::Unknown,
            // It ended just now: what it started has another parent.
            Err(_) => process,
        };
    }
    Asker::Unknown
}

/// The thread that the environment of a process has a mark of.
#[cfg(target_os = "linux")]
fn marked(environment: &[u8], data: &str, own: Option<&str>) -> Option<ThreadId> {
    let variables = environment.split(|&byte| byte == 0);
    let texts = variables.filter_map(|variable| std::str::from_utf8(variable).ok());
    let marks = texts.filter_map(|text| text.strip_prefix(MARK)?.strip_prefix('='));
    marks
        .filter(|&mark| Some(mark) != own)
        .find_map(|mark| read(mark, data))
}

/// Who started the process, where that still runs.
#[cfg(target_os = "linux")]
fn parent(process: i32) -> io::Result<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{process}/stat"))?;
    // Its name is in brackets, and may have some itself.
    let after = stat.rsplit_once(')').map(|(_, after)| after);
    let mut after = after.unwrap_or_default().split_whitespace().skip(1);
    let parent = after.next().and_then(|parent| parent.parse().ok());
    // How much memory it takes: one that ends gives that up, its environment
    // too, before it is out of the list.
    let runs = after.nth(18).is_some_and(|size| size != "0");
    parent
        .filter(|_| runs)
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// How what it says of itself begins, in the thread it writes to: that is the
/// user's to read, and the other agent's.
pub(crate) fn signed(from: ThreadId, title: &SharedString, text: &str) -> String {
    format!(
        "[From the agent of thread {}, \"{title}\", with the 618code command. \
         The user did not write this.]\n\n{text}",
        from.0
    )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    const DATA: &str = "/nowhere/a:b";

    /// What is found from a process that `sh` runs `script` for, which says
    /// a pid and stays.
    fn found(script: &str, mark: &str, own: Option<&str>) -> Asker {
        use std::io::BufRead;
        let mut shell = Command::new("sh")
            .args(["-c", script])
            .env(MARK, mark)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pid = String::new();
        let mut says = std::io::BufReader::new(shell.stdout.take().unwrap());
        says.read_line(&mut pid).unwrap();
        let found = above(pid.trim().parse().unwrap(), DATA, own);
        drop(shell.stdin.take());
        shell.wait().unwrap();
        found
    }

    #[test]
    fn an_agent_is_known_by_its_mark_and_by_that_of_who_started_it() {
        let of = |data| written(ThreadId(7), 1, data);
        let itself = "echo $$; read end";
        let took_it_off = format!("env -u {MARK} sh -c 'echo $$; read end'; true");
        let agent = Asker::Agent(ThreadId(7));
        assert_eq!(found(itself, &of(DATA), None), agent);
        assert_eq!(found(&took_it_off, &of(DATA), None), agent);
        // Of an app on another folder, which has a thread 7 too.
        assert_eq!(found(itself, &of("/nowhere/c"), None), Asker::User);
        // The app was started from there: the user's terminal in it.
        assert_eq!(found(itself, &of(DATA), Some(&of(DATA))), Asker::User);
        assert_eq!(found(itself, "7", None), Asker::User);
    }
    #[test]
    fn one_that_is_gone_is_not_the_user() {
        let mut gone = Command::new("true").spawn().unwrap();
        let process = gone.id() as i32;
        // Ended, first not waited for and then gone from the list.
        let stat = || std::fs::read_to_string(format!("/proc/{process}/stat")).unwrap();
        while !stat().contains(") Z ") {
            std::thread::yield_now();
        }
        assert_eq!(above(process, DATA, None), Asker::Unknown);
        gone.wait().unwrap();
        assert_eq!(above(process, DATA, None), Asker::Unknown);
    }
}
