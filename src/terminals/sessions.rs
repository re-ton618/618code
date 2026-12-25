//! The processes of a session: all that was started in a terminal, but for
//! what made a session of its own, as a service does that is to stay.

#![cfg(unix)]

use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};

#[cfg(target_os = "linux")]
use crate::format;

/// How long what is told to end has for it: a server may have something to
/// put away.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long what was killed takes to go at the most.
const KILLED_IN: Duration = Duration::from_millis(500);
const LOOKS_APART: Duration = Duration::from_millis(10);
/// The most of a command line that is told.
#[cfg(target_os = "linux")]
const LONGEST_LINE: usize = 60;

/// Ends the session of the shell that is process `leader`, all of its
/// process groups: they are told that their terminal is gone, as the system
/// itself tells only the shell and what is in front, and killed if they
/// stay. It waits until they are gone.
pub(super) fn end(leader: u32) {
    let Some(session) = pid(leader) else {
        return;
    };
    // One that was stopped hears it only as it goes on.
    tell(session, &[Signal::HUP, Signal::CONT]);
    if !gone_in(session, PATIENCE) {
        tell(session, &[Signal::KILL]);
        if !gone_in(session, KILLED_IN) {
            log::warn!("618code: something in the terminal of {leader} does not end");
        }
    }
}

fn pid(raw: u32) -> Option<Pid> {
    Pid::from_raw(i32::try_from(raw).ok()?)
}

fn number(of: Pid) -> u32 {
    of.as_raw_pid().unsigned_abs()
}

fn tell(session: Pid, signals: &[Signal]) {
    let groups: HashSet<Pid> = within(session).map(|of| of.group).collect();
    for group in groups {
        for &signal in signals {
            match kill_process_group(group, signal) {
                // It went by itself.
                Ok(()) | Err(Errno::SRCH) => {}
                Err(error) => log::warn!("618code: {group:?} is not told {signal:?}: {error}"),
            }
        }
    }
}

fn gone_in(session: Pid, time: Duration) -> bool {
    let until = Instant::now() + time;
    while within(session).next().is_some() {
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(LOOKS_APART);
    }
    true
}

/// A process that did not end yet.
#[derive(PartialEq)]
struct Process {
    id: Pid,
    group: Pid,
    session: Pid,
}

fn within(session: Pid) -> impl Iterator<Item = Process> {
    let all = processes().into_iter();
    all.filter(move |of| of.session == session)
}

impl Process {
    /// Whether it is there yet, and the same one as far as is asked here:
    /// its number may be another's by now.
    fn is_there(&self) -> bool {
        process(self.id).as_ref() == Some(self)
    }
}

/// The jobs of a shell, as they were when last looked for: the first process
/// of each, in the order of their numbers. A job is a process group of its
/// own, what the shell runs for itself is of its own one.
///
/// To look for them is to ask about every process there is, too much for each
/// second that a server runs behind its shell. As long as the process of a
/// job is there, so is the job, and only that one is asked about.
#[derive(Default)]
pub(super) struct Jobs(Vec<Process>);

impl Jobs {
    fn look(&mut self, leader: u32) {
        let Some(session) = pid(leader) else {
            return;
        };
        let jobs = within(session).filter(|of| of.group != session);
        self.0 = jobs.collect();
        self.0.sort_unstable_by_key(|of| of.id.as_raw_pid());
        let mut groups = HashSet::new();
        self.0.retain(|of| groups.insert(of.group));
    }

    /// What runs behind the shell `leader`, if anything does: the first of
    /// the jobs, by its command line.
    pub(super) fn behind(&mut self, leader: u32) -> Option<Option<String>> {
        if !self.0.first().is_some_and(Process::is_there) {
            self.look(leader);
        }
        Some(command_line(number(self.0.first()?.id)))
    }

    /// All of the shell `leader`, by their process groups.
    pub(super) fn all(&mut self, leader: u32) -> Vec<u32> {
        self.look(leader);
        self.0.iter().map(|of| number(of.group)).collect()
    }

    /// Those of `jobs` that are there yet.
    pub(super) fn left_of(&mut self, jobs: &[u32], leader: u32) -> Vec<u32> {
        let is_there = |job| {
            let mut found = self.0.iter();
            found.any(|of| number(of.group) == job && of.is_there())
        };
        if jobs.iter().copied().all(is_there) {
            return jobs.to_vec();
        }
        let mut left = self.all(leader);
        left.retain(|job| jobs.contains(job));
        left
    }
}

/// The processes of the session of the shell `leader`.
#[cfg(test)]
pub(super) fn all(leader: u32) -> Vec<u32> {
    within(pid(leader).unwrap())
        .map(|of| number(of.id))
        .collect()
}

/// Every process there is.
#[cfg(target_os = "linux")]
fn processes() -> Vec<Process> {
    let Ok(all) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    all.filter_map(|of| process(pid(of.ok()?.file_name().to_str()?.parse().ok()?)?))
        .collect()
}

/// What the system tells of the process. The kernel's own are of no session.
#[cfg(target_os = "linux")]
fn process(id: Pid) -> Option<Process> {
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    // After its name, which is in brackets and may have some.
    let (_, rest) = stat.rsplit_once(") ")?;
    let mut fields = rest.split(' ');
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    let mut number = |at| pid(fields.nth(at)?.parse().ok()?);
    Some(Process {
        id,
        group: number(1)?,
        session: number(0)?,
    })
}

#[cfg(not(target_os = "linux"))]
fn processes() -> Vec<Process> {
    listed(&["-ax"])
}

#[cfg(not(target_os = "linux"))]
fn process(id: Pid) -> Option<Process> {
    listed(&["-p", &id.to_string()]).pop()
}

/// What `ps` tells of `which` processes.
#[cfg(not(target_os = "linux"))]
fn listed(which: &[&str]) -> Vec<Process> {
    use rustix::process::{getpgid, getsid};

    let listed = std::process::Command::new("ps")
        .args(which)
        .args(["-o", "pid=,state="])
        .output();
    let Ok(listed) = listed else {
        return Vec::new();
    };
    let listed = String::from_utf8_lossy(&listed.stdout);
    let processes = listed.lines().filter_map(|line| {
        let (id, state) = line.trim().split_once(char::is_whitespace)?;
        if state.trim_start().starts_with('Z') {
            return None;
        }
        let id = pid(id.parse().ok()?)?;
        Some(Process {
            id,
            group: getpgid(Some(id)).ok()?,
            session: getsid(Some(id)).ok()?,
        })
    });
    processes.collect()
}

/// What the process was started as, without the folder its program is in, on
/// one line: "cargo run".
#[cfg(target_os = "linux")]
pub(super) fn command_line(process: u32) -> Option<String> {
    let line = std::fs::read(format!("/proc/{process}/cmdline")).ok()?;
    let line = String::from_utf8_lossy(&line);
    let mut words = line.trim_end_matches('\0').split('\0');
    let program = words.next().filter(|program| !program.is_empty())?;
    let program = program.rsplit('/').next().unwrap_or(program);
    let mut said = program.trim_start_matches('-').to_owned();
    for word in words {
        said.push(' ');
        said.push_str(word);
    }
    Some(format::one_line(&said, LONGEST_LINE))
}

/// Other systems do not tell without a program of theirs.
#[cfg(not(target_os = "linux"))]
pub(super) fn command_line(_: u32) -> Option<String> {
    None
}
