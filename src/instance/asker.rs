//! Who asks over the socket: whether it is an agent of this app, from the
//! shell it runs commands in, and in which thread.
//!
//! An agent's process has a mark in its environment ([`mark`]), and all it
//! starts gets that too. The system tells which process is at the other end,
//! and that one or one that started it has the mark. So what an agent asks in
//! the usual ways is known for its own, whatever the client says. It is no
//! wall: what runs as the user can take the mark off and leave its parents,
//! as it can type in the user's own terminal.

use nsh_core::prelude::SharedString;

use crate::agent::ThreadId;

/// The variable with the mark: the thread, the process of the app, and the
/// folder of its data. The numbers of threads are of that folder.
const MARK: &str = "CODE618_THREAD";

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
fn read(mark: &str, data: &str) -> Option<ThreadId> {
    let (thread, rest) = mark.split_once(':')?;
    let (_, of) = rest.split_once(':')?;
    (of == data).then_some(ThreadId(thread.parse().ok()?))
}

/// The thread whose agent is at the other end of `stream`.
#[cfg(target_os = "linux")]
pub(super) fn thread(
    stream: &std::os::unix::net::UnixStream,
    data: &std::path::Path,
) -> Option<ThreadId> {
    let peer = rustix::net::sockopt::socket_peercred(stream).ok()?;
    let own = std::env::var(MARK).ok();
    above(
        peer.pid.as_raw_nonzero().get(),
        &data.to_string_lossy(),
        own.as_deref(),
    )
}

/// Only Linux tells what is in the environment of another process.
#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn thread(_: &std::os::unix::net::UnixStream, _: &std::path::Path) -> Option<ThreadId> {
    None
}

/// The thread of the first process with a mark, from `process` up to this app.
/// `own` is the mark the app was itself started with, by an agent: its
/// terminals have that too, and they are the user's.
#[cfg(target_os = "linux")]
fn above(mut process: i32, data: &str, own: Option<&str>) -> Option<ThreadId> {
    /// More than anyone has: the processes may change as they are gone through.
    const DEEP: usize = 100;
    let name = format!("{MARK}=");
    for _ in 0..DEEP {
        if process <= 1 || process.unsigned_abs() == std::process::id() {
            return None;
        }
        let environment = std::fs::read(format!("/proc/{process}/environ")).unwrap_or_default();
        let found = environment
            .split(|&byte| byte == 0)
            .filter_map(|variable| std::str::from_utf8(variable).ok()?.strip_prefix(&name))
            .filter(|&mark| Some(mark) != own)
            .find_map(|mark| read(mark, data));
        if found.is_some() {
            return found;
        }
        process = parent(process)?;
    }
    None
}

#[cfg(target_os = "linux")]
fn parent(process: i32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    // Its name is in brackets, and may have some itself.
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(1)?.parse().ok()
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
    fn found(script: &str, mark: &str, own: Option<&str>) -> Option<ThreadId> {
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
        assert_eq!(found(itself, &of(DATA), None), Some(ThreadId(7)));
        assert_eq!(found(&took_it_off, &of(DATA), None), Some(ThreadId(7)));
        // Of an app on another folder, which has a thread 7 too.
        assert_eq!(found(itself, &of("/nowhere/c"), None), None);
        // The app was started from there: the user's terminal in it.
        assert_eq!(found(itself, &of(DATA), Some(&of(DATA))), None);
        assert_eq!(found(itself, "7", None), None);
    }
}
